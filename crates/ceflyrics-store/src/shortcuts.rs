//! Atajos: versículos, canciones y medios guardados con estrella. Port de `src/main/shortcuts.ts`.
//!
//! Un atajo guarda solo a qué apunta ("verse:RV1909:43003016", "song:12", "media:3"); el título y
//! el texto se leen al listar, así que si la canción se edita el atajo queda al día.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{Connection, params};

pub use ceflyrics_core::api::{Shortcut, ShortcutKind};

use crate::bible::BibleService;
use crate::media::{MediaItem, MediaService};
use crate::songs::SongService;
use crate::{Result, StoreError};

pub struct ShortcutService<'a> {
    db: &'a Connection,
    bible: &'a BibleService<'a>,
    songs: &'a SongService<'a>,
    media: &'a MediaService<'a>,
}

impl<'a> ShortcutService<'a> {
    pub fn new(
        db: &'a Connection,
        bible: &'a BibleService<'a>,
        songs: &'a SongService<'a>,
        media: &'a MediaService<'a>,
    ) -> Self {
        Self { db, bible, songs, media }
    }

    pub fn list(&self) -> Result<Vec<Shortcut>> {
        let mut statement = self.db.prepare("SELECT id, ref FROM shortcuts ORDER BY position, id")?;
        let rows: Vec<(i64, String)> =
            statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let files: HashMap<i64, MediaItem> = self.media.list()?.into_iter().map(|item| (item.id, item)).collect();
        let mut shortcuts = Vec::new();
        for (id, reference) in rows {
            match self.resolve(id, &reference, &files)? {
                Some(shortcut) => shortcuts.push(shortcut),
                // Lo que se borró de la biblioteca deja de ser un atajo.
                None => self.remove(id)?,
            }
        }
        Ok(shortcuts)
    }

    fn resolve(&self, id: i64, reference: &str, files: &HashMap<i64, MediaItem>) -> Result<Option<Shortcut>> {
        let parts: Vec<&str> = reference.split(':').collect();
        let kind = parts.first().copied().unwrap_or("");
        let first = parts.get(1).copied().unwrap_or("");
        let second = parts.get(2).copied().unwrap_or("");
        if kind == "verse" {
            let vid: i64 = second.parse().unwrap_or(0);
            return Ok(self.bible.verse(first, vid)?.map(|verse| Shortcut {
                id,
                reference: reference.to_string(),
                kind: ShortcutKind::Verse,
                title: format!("{} · {}", verse.label, first),
                text: verse.text,
                song_id: None,
                media: None,
            }));
        }
        if kind == "song" {
            let song_id: i64 = first.parse().unwrap_or(0);
            return Ok(self.songs.get(song_id)?.map(|song| Shortcut {
                id,
                reference: reference.to_string(),
                kind: ShortcutKind::Song,
                title: song.title.clone(),
                text: song.slides.first().map(|slide| slide.text.clone()).unwrap_or_default(),
                song_id: Some(song.id),
                media: None,
            }));
        }
        let media_id: i64 = first.parse().unwrap_or(0);
        Ok(files.get(&media_id).map(|media| Shortcut {
            id,
            reference: reference.to_string(),
            kind: ShortcutKind::Media,
            title: media.name.clone(),
            text: String::new(),
            song_id: None,
            media: Some(media.clone()),
        }))
    }

    /// Todos o ninguno. Los que ya estaban quedan en su lugar.
    pub fn add_many(&self, references: &[String]) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        for reference in references {
            self.add(reference)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn add(&self, reference: &str) -> Result<()> {
        static REF: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^(?:verse:[\w-]+:\d+|song:\d+|media:\d+)$").unwrap());
        if !REF.is_match(reference) {
            return Err(StoreError::Message("Atajo inválido".into()));
        }
        self.db.execute(
            "INSERT OR IGNORE INTO shortcuts (ref, position)
             VALUES (?1, (SELECT COALESCE(MAX(position), 0) + 1 FROM shortcuts))",
            params![reference],
        )?;
        Ok(())
    }

    pub fn reorder(&self, ids: &[i64]) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        for (index, id) in ids.iter().enumerate() {
            tx.execute("UPDATE shortcuts SET position = ?1 WHERE id = ?2", params![index as i64 + 1, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM shortcuts WHERE id = ?1", params![id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::open_in_memory;
    use tempfile::tempdir;

    #[test]
    fn agrega_lista_reordena_y_limpia_atajos_huerfanos() {
        let dir = tempdir().unwrap();
        let db = open_in_memory().unwrap();
        db.execute_batch(
            "INSERT INTO bibles (id, code, name, language, versification, license_kind)
             VALUES (1, 'RV1909', 'RV', 'es', 'rv1909', 'public_domain');
             INSERT INTO bible_books (bible_id, book_no, name) VALUES (1, 43, 'Juan');
             INSERT INTO verses (bible_id, vid, text) VALUES (1, 43003016, 'Texto de Juan');
             INSERT INTO songs (id, title, author) VALUES (5, 'Santo', 'Autor');
             INSERT INTO song_slides (song_id, position, label, text, return_notes) VALUES (5, 0, 'V1', 'Santo, santo', '');
             INSERT INTO songs_fts (rowid, title, lyrics) VALUES (5, 'Santo', 'Santo, santo');",
        )
        .unwrap();
        let media_folder = dir.path().join("media");
        {
            let bible = BibleService::new(&db);
            let songs = SongService::new(&db);
            let media = MediaService::with_thumbnail(&db, &media_folder, Box::new(|_, _| Some(vec![1])));
            std::fs::write(dir.path().join("foto.png"), "imagen").unwrap();
            media.add(&[dir.path().join("foto.png")]).unwrap();
            let shortcuts = ShortcutService::new(&db, &bible, &songs, &media);
            shortcuts.add("verse:RV1909:43003016").unwrap();
            shortcuts.add("song:5").unwrap();
            shortcuts.add("media:1").unwrap();
            assert!(shortcuts.add("cualquier cosa").is_err());

            let listed = shortcuts.list().unwrap();
            assert_eq!(listed.len(), 3);
            assert_eq!(listed[0].kind, ShortcutKind::Verse);
            assert_eq!(listed[0].title, "Juan 3:16 · RV1909");
            assert_eq!(listed[1].kind, ShortcutKind::Song);
            assert_eq!(listed[1].text, "Santo, santo");
            assert_eq!(listed[1].song_id, Some(5));
            assert_eq!(listed[2].kind, ShortcutKind::Media);
            assert_eq!(listed[2].title, "foto.png");

            let ids: Vec<i64> = listed.iter().map(|item| item.id).collect();
            shortcuts.reorder(&[ids[2], ids[0], ids[1]]).unwrap();
            let listed = shortcuts.list().unwrap();
            assert_eq!(
                listed.iter().map(|item| item.kind).collect::<Vec<_>>(),
                [ShortcutKind::Media, ShortcutKind::Verse, ShortcutKind::Song]
            );

            // De a muchos: el repetido no se duplica, y con uno inválido no entra ninguno.
            let many =
                |list: &[&str]| shortcuts.add_many(&list.iter().map(|item| item.to_string()).collect::<Vec<_>>());
            shortcuts.remove(ids[0]).unwrap();
            assert!(many(&["verse:RV1909:43003016", "cualquier cosa"]).is_err());
            assert_eq!(shortcuts.list().unwrap().len(), 2);
            many(&["song:5", "verse:RV1909:43003016"]).unwrap();
            let titles: Vec<_> = shortcuts.list().unwrap().into_iter().map(|item| item.title).collect();
            assert_eq!(titles, ["foto.png", "Santo", "Juan 3:16 · RV1909"]);

            // Si se borra la canción, el atajo deja de aparecer y se elimina de la base.
            songs.remove(5).unwrap();
            shortcuts.remove(ids[2]).unwrap();
            assert_eq!(shortcuts.list().unwrap().len(), 1);
            let count: i64 = db.query_row("SELECT COUNT(*) FROM shortcuts", [], |row| row.get(0)).unwrap();
            assert_eq!(count, 1);
        }
    }
}
