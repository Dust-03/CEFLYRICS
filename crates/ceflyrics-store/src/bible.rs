//! Biblia: listado, libros, capítulos, versículos y búsqueda por cita o por texto (FTS5).
//! Port de `src/main/bible/service.ts`.

use std::collections::{HashMap, HashSet};

use ceflyrics_core::reference::{parse_reference, reference_range};
use ceflyrics_core::vid::parse_vid;
use rusqlite::{Connection, params};

pub use ceflyrics_core::api::{BibleBook, BibleInfo, BibleSearchResult, BibleVerse};

use crate::Result;
use crate::settings::read_setting;

pub const FAVORITE_KEY: &str = "bible.favorite";

const MAX_TEXT_RESULTS: i64 = 200;

// Cada palabra va entre comillas para que el usuario no pueda escribir sintaxis de FTS5 sin querer.
fn exact_fts_query(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    Some(words.iter().map(|word| format!("\"{}\"", word.replace('"', "\"\""))).collect::<Vec<_>>().join(" "))
}

pub struct BibleService<'a> {
    db: &'a Connection,
}

impl<'a> BibleService<'a> {
    pub fn new(db: &'a Connection) -> Self {
        Self { db }
    }

    /// La favorita va primera: con esa abren la consola y los celulares.
    pub fn list(&self) -> Result<Vec<BibleInfo>> {
        let favorite = read_setting::<String>(self.db, FAVORITE_KEY).unwrap_or_default().unwrap_or_default();
        let mut statement =
            self.db.prepare("SELECT code, name, language, imported_by_user FROM bibles ORDER BY language DESC, id")?;
        let rows = statement.query_map([], |row| {
            let imported: i64 = row.get(3)?;
            let code: String = row.get(0)?;
            let favorite = code == favorite;
            Ok(BibleInfo { code, name: row.get(1)?, language: row.get(2)?, imported: imported != 0, favorite })
        })?;
        let mut bibles = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        bibles.sort_by_key(|bible| !bible.favorite);
        Ok(bibles)
    }

    pub fn books(&self, code: &str) -> Result<Vec<BibleBook>> {
        let mut statement = self.db.prepare(
            "SELECT bk.book_no AS book, bk.name,
                    COALESCE((SELECT MAX((v.vid / 1000) % 1000) FROM verses v
                     WHERE v.bible_id = b.id AND v.vid BETWEEN bk.book_no * 1000000 AND bk.book_no * 1000000 + 999999), 0) AS chapters
             FROM bible_books bk JOIN bibles b ON b.id = bk.bible_id
             WHERE b.code = ?1 ORDER BY bk.book_no",
        )?;
        let books = statement
            .query_map(params![code], |row| {
                Ok(BibleBook { book: row.get(0)?, name: row.get(1)?, chapters: row.get(2)? })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(books)
    }

    pub fn chapter(&self, code: &str, book: i64, chapter: i64) -> Result<Vec<BibleVerse>> {
        let from = book * 1_000_000 + chapter * 1_000;
        self.range(code, from, from + 999)
    }

    pub fn chapter_verse_ids(&self, code: &str, book: i64, chapter: i64) -> Result<Vec<i64>> {
        let from = book * 1_000_000 + chapter * 1_000;
        let mut statement = self.db.prepare(
            "SELECT v.vid FROM verses v JOIN bibles b ON b.id = v.bible_id
             WHERE b.code = ?1 AND v.vid BETWEEN ?2 AND ?3 ORDER BY v.vid",
        )?;
        let rows = statement.query_map(params![code, from, from + 999], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<i64>>>()?)
    }

    pub fn verse(&self, code: &str, vid: i64) -> Result<Option<BibleVerse>> {
        Ok(self.range(code, vid, vid)?.into_iter().next())
    }

    pub fn search(&self, code: &str, query: &str) -> Result<BibleSearchResult> {
        let reference = parse_reference(query);
        if let Some(reference) = reference {
            if let Some(chapter) = reference.chapter {
                let range = reference_range(&reference);
                return Ok(BibleSearchResult::Reference {
                    book: reference.book as i64,
                    chapter,
                    verses: self.range(code, range.from, range.to)?,
                });
            }
        }
        let book = reference.map(|reference| reference.book as i64);
        Ok(BibleSearchResult::Text { book, verses: self.text(code, query)? })
    }

    fn range(&self, code: &str, from: i64, to: i64) -> Result<Vec<BibleVerse>> {
        let mut statement = self.db.prepare(
            "SELECT v.vid, v.text FROM verses v JOIN bibles b ON b.id = v.bible_id
             WHERE b.code = ?1 AND v.vid BETWEEN ?2 AND ?3 ORDER BY v.vid",
        )?;
        let rows: Vec<(i64, String)> = statement
            .query_map(params![code, from, to], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        self.with_labels(code, rows)
    }

    fn text(&self, code: &str, query: &str) -> Result<Vec<BibleVerse>> {
        let Some(exact) = exact_fts_query(query) else {
            return Ok(Vec::new());
        };
        // Primero la palabra exacta. Después lo que empieza igual, para buscar mientras se escribe:
        // "amor" no debe arrancar por "Amorrheo".
        let mut rows = self.match_verses(code, &exact)?;
        if rows.len() < MAX_TEXT_RESULTS as usize {
            let mut seen: HashSet<i64> = rows.iter().map(|(vid, _)| *vid).collect();
            for row in self.match_verses(code, &format!("{exact}*"))? {
                if !seen.contains(&row.0) && rows.len() < MAX_TEXT_RESULTS as usize {
                    seen.insert(row.0);
                    rows.push(row);
                }
            }
        }
        self.with_labels(code, rows)
    }

    fn match_verses(&self, code: &str, query: &str) -> Result<Vec<(i64, String)>> {
        let mut statement = self.db.prepare(
            "SELECT v.vid, v.text FROM verses_fts
             JOIN verses v ON v.id = verses_fts.rowid
             JOIN bibles b ON b.id = v.bible_id
             WHERE verses_fts MATCH ?1 AND b.code = ?2 ORDER BY v.vid LIMIT ?3",
        )?;
        let rows = statement
            .query_map(params![query, code, MAX_TEXT_RESULTS], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    fn with_labels(&self, code: &str, rows: Vec<(i64, String)>) -> Result<Vec<BibleVerse>> {
        // Solo los nombres, y siempre de la base: una versión se puede borrar y volver a importar.
        let mut statement = self.db.prepare(
            "SELECT bk.book_no, bk.name FROM bible_books bk JOIN bibles b ON b.id = bk.bible_id WHERE b.code = ?1",
        )?;
        let names: HashMap<i64, String> = statement
            .query_map(params![code], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows
            .into_iter()
            .map(|(vid, text)| {
                let reference = parse_vid(vid);
                let name = names.get(&reference.book).cloned().unwrap_or_else(|| "undefined".into());
                BibleVerse { vid, text, label: format!("{name} {}:{}", reference.chapter, reference.verse) }
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::open_in_memory;
    use crate::settings::write_setting_owned;
    use ceflyrics_core::vid::make_vid;

    fn fixture() -> Connection {
        let db = open_in_memory().unwrap();
        db.execute_batch(
            "INSERT INTO bibles (id, code, name, language, versification, license_kind, source, imported_by_user)
             VALUES (1, 'RV1909', 'Reina-Valera 1909', 'es', 'rv1909', 'public_domain', NULL, 0);
             INSERT INTO bible_books (bible_id, book_no, name) VALUES (1, 43, 'Juan'), (1, 45, 'Romanos');
             INSERT INTO verses (bible_id, vid, text) VALUES
               (1, 43003016, 'Porque de tal manera amó Dios al mundo'),
               (1, 43003017, 'Porque no envió Dios a su Hijo al mundo'),
               (1, 43003018, 'El que en él cree, no es condenado'),
               (1, 45008028, 'Y sabemos que a los que aman a Dios, todas las cosas les ayudan a bien'),
               (1, 45008029, 'Porque a los que antes conoció, también los predestinó');
            ",
        )
        .unwrap();
        db
    }

    #[test]
    fn lista_y_libros() {
        let db = fixture();
        let bible = BibleService::new(&db);
        let list = bible.list().unwrap();
        assert_eq!(
            list,
            vec![BibleInfo {
                code: "RV1909".into(),
                name: "Reina-Valera 1909".into(),
                language: "es".into(),
                imported: false,
                favorite: false
            }]
        );
        let books = bible.books("RV1909").unwrap();
        assert_eq!(books.len(), 2);
        assert_eq!(books[0].name, "Juan");
        assert_eq!(books[0].chapters, 3);
        assert_eq!(books[1].chapters, 8);
        assert!(bible.books("NOEXISTE").unwrap().is_empty());
    }

    #[test]
    fn la_favorita_va_primera_y_si_falta_queda_el_orden_de_siempre() {
        let db = fixture();
        db.execute(
            "INSERT INTO bibles (code, name, language, versification, license_kind) VALUES ('KJV', 'King James', 'en', 'kjv', 'public_domain')",
            [],
        )
        .unwrap();
        let bible = BibleService::new(&db);
        let codes = || bible.list().unwrap().into_iter().map(|item| (item.code, item.favorite)).collect::<Vec<_>>();
        let usual = [("RV1909".to_string(), false), ("KJV".to_string(), false)];
        assert_eq!(codes(), usual);
        write_setting_owned(&db, FAVORITE_KEY, &"KJV").unwrap();
        assert_eq!(codes(), [("KJV".to_string(), true), ("RV1909".to_string(), false)]);
        write_setting_owned(&db, FAVORITE_KEY, &"BORRADA").unwrap();
        assert_eq!(codes(), usual);
    }

    #[test]
    fn capitulo_y_versiculo() {
        let db = fixture();
        let bible = BibleService::new(&db);
        let chapter = bible.chapter("RV1909", 43, 3).unwrap();
        assert_eq!(chapter.len(), 3);
        assert_eq!(chapter[0].vid, 43_003_016);
        assert_eq!(chapter[0].label, "Juan 3:16");
        assert_eq!(bible.chapter_verse_ids("RV1909", 43, 3).unwrap(), vec![43_003_016, 43_003_017, 43_003_018]);
        assert_eq!(bible.verse("RV1909", 43_003_016).unwrap().unwrap().text, "Porque de tal manera amó Dios al mundo");
        assert_eq!(bible.verse("RV1909", make_vid(43, 3, 20)).unwrap(), None);
    }

    #[test]
    fn busca_por_cita() {
        let db = fixture();
        let bible = BibleService::new(&db);
        match bible.search("RV1909", "juan 3:16").unwrap() {
            BibleSearchResult::Reference { book, chapter, verses } => {
                assert_eq!((book, chapter), (43, 3));
                assert_eq!(verses.len(), 1);
                assert_eq!(verses[0].vid, 43_003_016);
            }
            other => panic!("resultado inesperado: {other:?}"),
        }
        match bible.search("RV1909", "romanos 8").unwrap() {
            BibleSearchResult::Reference { verses, .. } => assert_eq!(verses.len(), 2),
            other => panic!("resultado inesperado: {other:?}"),
        }
    }

    #[test]
    fn busca_por_texto_sin_acentos_y_por_prefijo() {
        let db = fixture();
        let bible = BibleService::new(&db);
        let search = |query: &str| match bible.search("RV1909", query).unwrap() {
            BibleSearchResult::Text { book, verses } => (book, verses),
            BibleSearchResult::Reference { .. } => panic!("se esperaba texto"),
        };
        // "amo" y "am" también son abreviaturas de Amós: el original las devuelve como pista de libro
        // aunque la búsqueda sea por texto.
        let (book, found) = search("amo");
        assert_eq!(book, Some(30));
        assert_eq!(found.first().unwrap().vid, 43_003_016);
        assert_eq!(search("aman").0, None);
        assert!(search("aman").1.iter().any(|verse| verse.vid == 45_008_028));
        assert_eq!(search("am").0, Some(30));
        assert!(search("am").1.iter().any(|verse| verse.vid == 43_003_016));
        assert!(search("   ").1.is_empty());
    }
}
