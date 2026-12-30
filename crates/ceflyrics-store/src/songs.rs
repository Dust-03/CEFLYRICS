//! Canciones con diapositivas y búsqueda FTS5. Port de `src/main/songs.ts`.

use ceflyrics_core::lan::MAX_SONG_RESULTS;
use ceflyrics_core::song_text::{SongSlide, parse_song_text};
use rusqlite::{Connection, OptionalExtension, Row, params};

pub use ceflyrics_core::api::{Song, SongInput, SongSummary};

use crate::{Result, StoreError};

pub fn fts_query(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    Some(words.iter().map(|word| format!("\"{}\"*", word.replace('"', "\"\""))).collect::<Vec<_>>().join(" "))
}

fn summary_from_row(row: &Row<'_>) -> rusqlite::Result<SongSummary> {
    Ok(SongSummary { id: row.get(0)?, title: row.get(1)?, author: row.get(2)?, line: String::new() })
}

pub struct SongService<'a> {
    db: &'a Connection,
}

impl<'a> SongService<'a> {
    pub fn new(db: &'a Connection) -> Self {
        Self { db }
    }

    pub fn list(&self, query: &str) -> Result<Vec<SongSummary>> {
        match fts_query(query) {
            None => {
                let mut statement =
                    self.db.prepare("SELECT id, title, author FROM songs ORDER BY title COLLATE NOCASE LIMIT ?1")?;
                let rows = statement.query_map(params![MAX_SONG_RESULTS as i64], summary_from_row)?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            }
            Some(match_query) => {
                let mut statement = self.db.prepare(
                    "SELECT s.id, s.title, s.author, snippet(songs_fts, 1, '', '', '…', 12) FROM songs_fts
                     JOIN songs s ON s.id = songs_fts.rowid
                     WHERE songs_fts MATCH ?1 ORDER BY rank LIMIT ?2",
                )?;
                let rows = statement.query_map(params![match_query, MAX_SONG_RESULTS as i64], |row| {
                    let line = row.get::<_, String>(3)?.split_whitespace().collect::<Vec<_>>().join(" ");
                    Ok(SongSummary { line, ..summary_from_row(row)? })
                })?;
                Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            }
        }
    }

    // Sin el tope de la lista: para importar sin duplicar y para exportar, hacen falta todas.
    pub fn all(&self) -> Result<Vec<SongSummary>> {
        let mut statement = self.db.prepare("SELECT id, title, author FROM songs ORDER BY title COLLATE NOCASE")?;
        let rows = statement.query_map([], summary_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // La letra de cada canción, para reconocer al importar las que ya están con otro título.
    pub fn all_lyrics(&self) -> Result<Vec<String>> {
        let mut statement = self.db.prepare("SELECT song_id, text FROM song_slides ORDER BY song_id, position")?;
        let mut rows = statement.query([])?;
        let mut lyrics: Vec<String> = Vec::new();
        let mut last = None;
        while let Some(row) = rows.next()? {
            let (id, text): (i64, String) = (row.get(0)?, row.get(1)?);
            match lyrics.last_mut().filter(|_| last == Some(id)) {
                Some(song) => {
                    song.push('\n');
                    song.push_str(&text);
                }
                None => lyrics.push(text),
            }
            last = Some(id);
        }
        Ok(lyrics)
    }

    pub fn get(&self, id: i64) -> Result<Option<Song>> {
        let song: Option<SongSummary> = self
            .db
            .query_row("SELECT id, title, author FROM songs WHERE id = ?1", params![id], summary_from_row)
            .optional()?;
        let Some(song) = song else {
            return Ok(None);
        };
        let mut statement = self.db.prepare(
            "SELECT label, text, return_notes AS returnNotes FROM song_slides
             WHERE song_id = ?1 ORDER BY position",
        )?;
        let slides = statement
            .query_map(params![id], |row| {
                Ok(SongSlide { label: row.get(0)?, text: row.get(1)?, return_notes: row.get(2)? })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some(Song { id: song.id, title: song.title, author: song.author, slides }))
    }

    pub fn save(&self, input: &SongInput) -> Result<i64> {
        let clean_title = input.title.trim().to_string();
        let slides = parse_song_text(&input.text);
        if clean_title.is_empty() {
            return Err(StoreError::Message("Falta el título de la canción".into()));
        }
        if slides.is_empty() {
            return Err(StoreError::Message("Falta la letra de la canción".into()));
        }
        let author = input.author.trim();
        let tx = self.db.unchecked_transaction()?;
        let song_id = match input.id.filter(|id| *id != 0) {
            Some(song_id) => {
                tx.execute(
                    "UPDATE songs SET title = ?1, author = ?2, updated_at = datetime('now') WHERE id = ?3",
                    params![clean_title, author, song_id],
                )?;
                tx.execute("DELETE FROM song_slides WHERE song_id = ?1", params![song_id])?;
                tx.execute("DELETE FROM songs_fts WHERE rowid = ?1", params![song_id])?;
                song_id
            }
            None => {
                tx.execute("INSERT INTO songs (title, author) VALUES (?1, ?2)", params![clean_title, author])?;
                tx.last_insert_rowid()
            }
        };
        {
            let mut add_slide = tx.prepare(
                "INSERT INTO song_slides (song_id, position, label, text, return_notes)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for (position, slide) in slides.iter().enumerate() {
                add_slide.execute(params![song_id, position as i64, slide.label, slide.text, slide.return_notes])?;
            }
        }
        let lyrics = slides.iter().map(|slide| slide.text.as_str()).collect::<Vec<_>>().join("\n");
        tx.execute(
            "INSERT INTO songs_fts (rowid, title, lyrics) VALUES (?1, ?2, ?3)",
            params![song_id, clean_title, lyrics],
        )?;
        tx.commit()?;
        Ok(song_id)
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute("DELETE FROM songs WHERE id = ?1", params![id])?;
        tx.execute("DELETE FROM songs_fts WHERE rowid = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::open_in_memory;

    const LYRICS: &str = "Primera estrofa\nsegunda línea\n\nCoro\nEl coro\n// entra la batería\n\n[Verso 2]\nOtra estrofa\n\nPuente:\nEl puente";

    fn input(id: Option<i64>, title: &str, text: &str) -> SongInput {
        SongInput { id, title: title.into(), author: "Autor".into(), text: text.into() }
    }

    #[test]
    fn guarda_busca_sin_acentos_edita_y_borra() {
        let db = open_in_memory().unwrap();
        let songs = SongService::new(&db);
        let id = songs.save(&input(None, "Canción de prueba", LYRICS)).unwrap();

        assert_eq!(songs.get(id).unwrap().unwrap().slides.len(), 4);
        assert_eq!(songs.list("cancion").unwrap().iter().map(|s| s.id).collect::<Vec<_>>(), [id]);
        assert_eq!(songs.list("linea").unwrap().iter().map(|s| s.id).collect::<Vec<_>>(), [id]);
        assert!(songs.list("nada que ver").unwrap().is_empty());

        songs.save(&input(Some(id), "Otro título", "Letra nueva")).unwrap();
        let song = songs.get(id).unwrap().unwrap();
        assert_eq!(song.title, "Otro título");
        assert_eq!(song.slides[0].text, "Letra nueva");
        assert!(songs.list("estrofa").unwrap().is_empty());
        assert_eq!(songs.list("nueva").unwrap().iter().map(|s| s.id).collect::<Vec<_>>(), [id]);

        songs.remove(id).unwrap();
        assert!(songs.get(id).unwrap().is_none());
        assert!(songs.list("nueva").unwrap().is_empty());
        let count: i64 = db.query_row("SELECT COUNT(*) FROM song_slides", [], |row| row.get(0)).unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn no_guarda_una_cancion_sin_titulo_o_sin_letra() {
        let db = open_in_memory().unwrap();
        let songs = SongService::new(&db);
        let error = songs.save(&input(None, " ", "Letra")).unwrap_err().to_string();
        assert!(error.contains("título"));
        let error = songs.save(&input(None, "Título", " ")).unwrap_err().to_string();
        assert!(error.contains("letra"));
    }

    #[test]
    fn la_busqueda_es_por_prefijo_y_por_titulo() {
        let db = open_in_memory().unwrap();
        let songs = SongService::new(&db);
        songs.save(&input(None, "Sublime gracia", "Coro: gracia inmensa")).unwrap();
        assert_eq!(songs.list("sub").unwrap().len(), 1);
        assert_eq!(songs.list("gracia").unwrap().len(), 1);
        assert!(songs.list("\"malformada").unwrap().is_empty());
    }

    #[test]
    fn cierra_la_base_y_el_fts_queda_consistente() {
        let db = open_in_memory().unwrap();
        let songs = SongService::new(&db);
        let id = songs.save(&input(None, "Uno", "Primera letra")).unwrap();
        songs.save(&input(Some(id), "Uno bis", "Segunda letra")).unwrap();
        assert_eq!(songs.list("primera").unwrap().len(), 0);
        assert_eq!(songs.list("segunda").unwrap().len(), 1);
        songs.remove(id).unwrap();
        assert_eq!(songs.all().unwrap().len(), 0);
    }
}
