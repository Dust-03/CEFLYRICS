//! Importar biblias propias (USFM, SFM o XML) y borrarlas. Port de `src/main/bible/import.ts`.
//! Las biblias con derechos no vienen con el programa: las carga el usuario, bajo su responsabilidad.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use ceflyrics_core::util::js_slice;
use regex::Regex;
use rusqlite::{Connection, params};

use crate::books::BOOK_CODES;
use crate::song_import::{ImportResult, RejectedImport, decode_text};
use crate::usfm::parse_usfm;
use crate::xml_bible::parse_bible_xml;
use crate::{Result, StoreError};

pub const BIBLE_EXTENSIONS: [&str; 5] = ["usfm", "sfm", "txt", "xml", "xmm"];
const MAX_NAME: usize = 60;

#[derive(Debug, Clone)]
struct ParsedBook {
    number: i64,
    name: String,
    verses: Vec<(i64, String)>,
}

fn basename(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

fn extension(path: &Path) -> String {
    path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub struct BibleImporter<'a> {
    db: &'a Connection,
}

impl<'a> BibleImporter<'a> {
    pub fn new(db: &'a Connection) -> Self {
        Self { db }
    }

    fn read_usfm(&self, source: &str) -> std::result::Result<ParsedBook, String> {
        let book = parse_usfm(source)?;
        let upper = book.code.to_uppercase();
        let Some(index) = BOOK_CODES.iter().position(|code| *code == upper) else {
            let shown = if book.code.is_empty() { "sin código" } else { book.code.as_str() };
            return Err(format!("el libro {shown} no es de los 66 que maneja el programa"));
        };
        if book.verses.is_empty() {
            return Err("no tiene versículos".into());
        }
        let number = index as i64 + 1;
        let verses: Vec<(i64, String)> = book
            .verses
            .into_iter()
            .filter(|verse| !verse.text.is_empty())
            .map(|verse| (number * 1_000_000 + verse.chapter * 1_000 + verse.verse, verse.text))
            .collect();
        let name = if book.name.trim().is_empty() { book.code.clone() } else { book.name.trim().to_string() };
        Ok(ParsedBook { number, name, verses })
    }

    // Si el archivo no trae los nombres, se usan los de la Biblia en español de fábrica.
    fn book_name(&self, number: i64) -> String {
        let from_db: Option<String> = self
            .db
            .query_row(
                "SELECT bk.name FROM bible_books bk JOIN bibles b ON b.id = bk.bible_id
                 WHERE b.code = 'RV1909' AND bk.book_no = ?1",
                params![number],
                |row| row.get(0),
            )
            .ok();
        from_db.unwrap_or_else(|| {
            if (1..=66).contains(&number) { BOOK_CODES[number as usize - 1].to_string() } else { String::new() }
        })
    }

    fn read(&self, file: &Path, rejected: &mut Vec<RejectedImport>) -> std::result::Result<Vec<ParsedBook>, String> {
        let data = fs::read(file).map_err(|error| error.to_string())?;
        let source = decode_text(&data);
        let ext = extension(file);
        if ext != "xml" && ext != "xmm" {
            return Ok(vec![self.read_usfm(&source)?]);
        }
        let name_of = |number: i64| self.book_name(number);
        let parsed = parse_bible_xml(&source, &name_of)?;
        if !parsed.skipped.is_empty() {
            rejected.push(RejectedImport {
                name: basename(file),
                reason: format!("no entraron: {}", parsed.skipped.join(", ")),
            });
        }
        Ok(parsed
            .books
            .into_iter()
            .map(|book| ParsedBook {
                number: book.number,
                name: book.name,
                verses: book
                    .verses
                    .into_iter()
                    .map(|verse| (book.number * 1_000_000 + verse.chapter * 1_000 + verse.verse, verse.text))
                    .collect(),
            })
            .collect())
    }

    pub fn import(&self, files: &[impl AsRef<Path>], code: &str, name: &str) -> Result<ImportResult> {
        let clean_code = code.trim().to_uppercase();
        let clean_name = js_slice(name.trim(), MAX_NAME);
        static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9-]{2,12}$").unwrap());
        if !CODE.is_match(&clean_code) {
            return Err(StoreError::Message("La sigla va de 2 a 12 letras o números".into()));
        }
        if clean_name.is_empty() {
            return Err(StoreError::Message("Falta el nombre de la Biblia".into()));
        }
        let exists: i64 =
            self.db.query_row("SELECT COUNT(*) FROM bibles WHERE code = ?1", params![clean_code], |row| row.get(0))?;
        if exists > 0 {
            return Err(StoreError::Message(format!("Ya hay una Biblia con la sigla {clean_code}")));
        }

        let mut books: Vec<ParsedBook> = Vec::new();
        let mut seen: HashMap<i64, ()> = HashMap::new();
        let mut result = ImportResult::default();
        for file in files {
            let file = file.as_ref();
            let read = self.read(file, &mut result.rejected);
            let list = match read {
                Ok(list) => list,
                Err(error) => {
                    result.rejected.push(RejectedImport { name: basename(file), reason: error });
                    continue;
                }
            };
            for book in list {
                if seen.contains_key(&book.number) {
                    result
                        .rejected
                        .push(RejectedImport { name: basename(file), reason: format!("{} está repetido", book.name) });
                    break;
                }
                seen.insert(book.number, ());
                books.push(book);
            }
        }
        if books.is_empty() {
            return Ok(result);
        }

        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO bibles (code, name, language, versification, license_kind, imported_by_user)
             VALUES (?1, ?2, 'es', 'kjv', 'user_imported', 1)",
            params![clean_code, clean_name],
        )?;
        let bible_id = tx.last_insert_rowid();
        for book in &books {
            tx.execute(
                "INSERT INTO bible_books (bible_id, book_no, name) VALUES (?1, ?2, ?3)",
                params![bible_id, book.number, book.name],
            )?;
            for (vid, text) in &book.verses {
                // Un versículo repetido gana el último. Con OR REPLACE no corre el trigger que limpia el buscador.
                tx.execute(
                    "INSERT INTO verses (bible_id, vid, text) VALUES (?1, ?2, ?3)
                     ON CONFLICT (bible_id, vid) DO UPDATE SET text = excluded.text",
                    params![bible_id, vid, text],
                )?;
            }
        }
        tx.commit()?;
        result.added = books.len() as i64;
        Ok(result)
    }

    // Las de fábrica no se borran.
    pub fn remove(&self, code: &str) -> Result<()> {
        self.db.execute("DELETE FROM bibles WHERE code = ?1 AND imported_by_user = 1", params![code])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bible::BibleService;
    use crate::database::open_in_memory;
    use tempfile::tempdir;

    #[test]
    fn importa_un_usfm_y_se_puede_buscar_y_borrar() {
        let dir = tempdir().unwrap();
        let db = open_in_memory().unwrap();
        let importer = BibleImporter::new(&db);
        let usfm = dir.path().join("juan.usfm");
        fs::write(&usfm, "\\id JHN\n\\h Juan\n\\c 3\n\\p\n\\v 16 Texto importado\n").unwrap();
        let result = importer.import(&[&usfm], "MIA", "Mía").unwrap();
        assert_eq!(result, ImportResult { added: 1, ..Default::default() });

        let bible = BibleService::new(&db);
        assert_eq!(bible.verse("MIA", 43_003_016).unwrap().unwrap().text, "Texto importado");
        assert_eq!(bible.verse("MIA", 43_003_016).unwrap().unwrap().label, "Juan 3:16");
        match bible.search("MIA", "importado").unwrap() {
            crate::bible::BibleSearchResult::Text { verses, .. } => assert_eq!(verses.len(), 1),
            other => panic!("resultado inesperado: {other:?}"),
        }

        let error = importer.import(&[&usfm], "MIA", "Otra").unwrap_err().to_string();
        assert!(error.contains("Ya hay una Biblia con la sigla MIA"), "{error}");
        let error = importer.import(&[&usfm], "X", "X").unwrap_err().to_string();
        assert!(error.contains("sigla"), "{error}");
        let error = importer.import(&[&usfm], "OTRA", " ").unwrap_err().to_string();
        assert!(error.contains("nombre"), "{error}");

        importer.remove("MIA").unwrap();
        assert!(bible.verse("MIA", 43_003_016).unwrap().is_none());
    }

    #[test]
    fn los_archivos_invalidos_se_rechazan_sin_frenar_a_los_demas() {
        let dir = tempdir().unwrap();
        let db = open_in_memory().unwrap();
        let importer = BibleImporter::new(&db);
        let good = dir.path().join("gen.xml");
        fs::write(&good, r#"<XMLBIBLE><BIBLEBOOK bnumber="1" bname="Génesis"><CHAPTER cnumber="1"><VERS vnumber="1">Principio</VERS></CHAPTER></BIBLEBOOK></XMLBIBLE>"#).unwrap();
        let bad = dir.path().join("roto.usfm");
        fs::write(&bad, "\\id JHN\n\\c 1\n\\p\n\\v 1 Texto\n\\zzz raro\n").unwrap();
        let result = importer.import(&[&bad, &good], "MIX", "Mezcla").unwrap();
        assert_eq!(result.added, 1);
        assert_eq!(result.rejected.len(), 1);
        assert_eq!(result.rejected[0].name, "roto.usfm");
        assert!(result.rejected[0].reason.contains("marcador desconocido"));
        let bible = BibleService::new(&db);
        assert_eq!(bible.verse("MIX", 1_001_001).unwrap().unwrap().text, "Principio");
    }
}
