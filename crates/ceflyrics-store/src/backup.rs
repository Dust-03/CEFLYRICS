//! Respaldo de todos los datos en un solo archivo `.ceflyrics`: una línea de JSON con las tablas
//! y, detrás, los bytes de las fotos y los videos. Port de `src/main/backup.ts`.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use ceflyrics_core::theme::parse_theme;
use regex::Regex;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, params, params_from_iter};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub use ceflyrics_core::api::DataCounts;

use crate::media::{MEDIA_EXTENSIONS, hash_file};
use crate::{Result, StoreError};

const FORMAT: &str = "ceflyrics-datos";
// Así la escribía la 1.1.0, antes de que el programa pasara a llamarse con y.
const OLD_FORMAT: &str = "ceflirics-datos";
const VERSION: u32 = 1;
const MAX_HEADER: u64 = 512 * 1024 * 1024;

// Lo que pasa de una PC a otra. De las biblias van solo las importadas: las otras vienen con el
// programa. El PIN y los celulares no viajan: cada PC vincula los suyos.
const TABLES: &[(&str, &[&str])] = &[
    ("songs", &["id", "title", "author", "created_at", "updated_at"]),
    ("song_slides", &["id", "song_id", "position", "label", "text", "return_notes"]),
    ("media", &["id", "sha256", "kind", "ext", "original_name", "size", "created_at"]),
    ("themes", &["id", "name", "definition_json"]),
    ("timers", &["id", "name", "kind", "seconds", "clock", "message"]),
    ("shortcuts", &["id", "ref", "position"]),
];
const SETTINGS: [&str; 4] =
    ["themes.assignment", "themes.hidden", crate::bible::FAVORITE_KEY, crate::settings::KEY_BUTTONS_KEY];

fn file_name_re() -> &'static Regex {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([0-9a-f]{64})(\.thumb)?\.([a-z0-9]+)$").unwrap());
    &RE
}

// Un video convertido para la tele se llama como el original: su huella viaja aparte (`sha256`).
fn is_convertible(name: &str) -> bool {
    name.ends_with(".mp4") || name.ends_with(".m4v")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedBibleBook {
    pub book_no: i64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedBible {
    pub code: String,
    pub name: String,
    pub language: String,
    pub versification: String,
    pub books: Vec<SavedBibleBook>,
    pub verses: Vec<(i64, String)>,
}

#[derive(Debug, Clone)]
struct DataFile {
    name: String,
    size: u64,
    sha256: Option<String>,
}

#[derive(Debug, Clone)]
struct BackupHeader {
    tables: HashMap<String, Vec<Map<String, Value>>>,
    settings: Vec<Map<String, Value>>,
    files: Vec<DataFile>,
    bibles: Vec<SavedBible>,
}

fn invalid() -> StoreError {
    StoreError::Message("El archivo no es una copia de datos de CEFLYRICS".into())
}

fn counts_from_header(header: &BackupHeader) -> DataCounts {
    let len = |table: &str| header.tables.get(table).map(|rows| rows.len() as i64).unwrap_or(0);
    DataCounts {
        songs: len("songs"),
        media: len("media"),
        themes: len("themes"),
        timers: len("timers"),
        shortcuts: len("shortcuts"),
        bibles: header.bibles.len() as i64,
        missing: Vec::new(),
    }
}

// String(value) de JavaScript, para validar nombres y extensiones que vienen de afuera.
fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(Some(other)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

fn value_number(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Number(n)) => n.as_f64().filter(|n| n.is_finite()),
        _ => None,
    }
}

fn value_integer(value: Option<&Value>) -> Option<i64> {
    let number = value_number(value)?;
    if number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0 { Some(number as i64) } else { None }
}

// El archivo viene de afuera: no se da nada por bueno.
fn check_header(input: &Value) -> Result<BackupHeader> {
    let object = input.as_object().ok_or_else(invalid)?;
    let format = object.get("format").and_then(Value::as_str).unwrap_or("");
    if format != FORMAT && format != OLD_FORMAT {
        return Err(invalid());
    }
    if value_number(object.get("version")) != Some(VERSION as f64) {
        return Err(invalid());
    }
    let files_value = object.get("files").and_then(Value::as_array).ok_or_else(invalid)?;
    let settings_value = object.get("settings").and_then(Value::as_array).ok_or_else(invalid)?;
    let tables_value = object.get("tables").and_then(Value::as_object);
    let mut tables: HashMap<String, Vec<Map<String, Value>>> = HashMap::new();
    for (table, _) in TABLES {
        let rows = tables_value.and_then(|tables| tables.get(*table)).and_then(Value::as_array).ok_or_else(invalid)?;
        let mut result = Vec::with_capacity(rows.len());
        for row in rows {
            result.push(row.as_object().ok_or_else(invalid)?.clone());
        }
        tables.insert((*table).to_string(), result);
    }

    let mut files = Vec::with_capacity(files_value.len());
    for entry in files_value {
        let entry = entry.as_object().ok_or_else(invalid)?;
        let name = js_string(entry.get("name"));
        let captures = file_name_re().captures(&name).ok_or_else(invalid)?;
        let ext = captures.get(3).map(|m| m.as_str()).unwrap_or("");
        if !MEDIA_EXTENSIONS.contains(&ext) {
            return Err(invalid());
        }
        let size = value_number(entry.get("size")).ok_or_else(invalid)?;
        if size.fract() != 0.0 || size < 0.0 || size.abs() > 9_007_199_254_740_991.0 {
            return Err(invalid());
        }
        let sha256 = entry.get("sha256").and_then(Value::as_str).map(String::from);
        files.push(DataFile { name, size: size as u64, sha256 });
    }

    for row in &tables["media"] {
        let sha256 = js_string(row.get("sha256"));
        let ext = js_string(row.get("ext"));
        if !file_name_re().is_match(&format!("{sha256}.{ext}")) || !MEDIA_EXTENSIONS.contains(&ext.as_str()) {
            return Err(invalid());
        }
    }
    for row in &tables["themes"] {
        let Some(Value::String(definition)) = row.get("definition_json") else {
            return Err(invalid());
        };
        let parsed: Value = serde_json::from_str(definition).map_err(|_| invalid())?;
        if parse_theme(&parsed).is_none() {
            return Err(invalid());
        }
    }

    let mut bibles = Vec::new();
    if let Some(value) = object.get("bibles") {
        let list = value.as_array().ok_or_else(invalid)?;
        for bible in list {
            let bible = bible.as_object().ok_or_else(invalid)?;
            static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9-]{1,12}$").unwrap());
            let code = js_string(bible.get("code"));
            if !CODE.is_match(&code) || !bible.get("name").is_some_and(Value::is_string) {
                return Err(invalid());
            }
            let books_value = bible.get("books").and_then(Value::as_array).ok_or_else(invalid)?;
            let verses_value = bible.get("verses").and_then(Value::as_array).ok_or_else(invalid)?;
            let mut verses = Vec::with_capacity(verses_value.len());
            for verse in verses_value {
                let items = verse.as_array().ok_or_else(invalid)?;
                let vid = value_integer(items.first()).ok_or_else(invalid)?;
                let text = items.get(1).and_then(Value::as_str).ok_or_else(invalid)?;
                verses.push((vid, text.to_string()));
            }
            let mut books = Vec::with_capacity(books_value.len());
            for book in books_value {
                let book = book.as_object().ok_or_else(invalid)?;
                books.push(SavedBibleBook {
                    book_no: value_integer(book.get("book_no")).ok_or_else(invalid)?,
                    name: js_string(book.get("name")),
                });
            }
            bibles.push(SavedBible {
                code: bible.get("code").and_then(Value::as_str).unwrap_or(&code).to_string(),
                name: bible.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                language: bible.get("language").and_then(Value::as_str).unwrap_or("").to_string(),
                versification: bible.get("versification").and_then(Value::as_str).unwrap_or("").to_string(),
                books,
                verses,
            });
        }
    }

    let settings = settings_value
        .iter()
        .map(|entry| entry.as_object().cloned().ok_or_else(invalid))
        .collect::<Result<Vec<_>>>()?;
    Ok(BackupHeader { tables, settings, files, bibles })
}

fn read_header(source: &Path) -> Result<(BackupHeader, u64)> {
    let mut file = File::open(source)?;
    let mut header_bytes: Vec<u8> = Vec::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut start: u64 = 0;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Err(invalid());
        }
        if let Some(end) = buffer[..read].iter().position(|byte| *byte == b'\n') {
            header_bytes.extend_from_slice(&buffer[..end]);
            start += end as u64 + 1;
            break;
        }
        header_bytes.extend_from_slice(&buffer[..read]);
        start += read as u64;
        if header_bytes.len() as u64 > MAX_HEADER {
            return Err(invalid());
        }
    }
    let text = String::from_utf8_lossy(&header_bytes);
    let value: Value = serde_json::from_str(&text).map_err(|_| invalid())?;
    let header = check_header(&value)?;
    Ok((header, start))
}

fn sqlite_ref_to_json(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(number) => json!(number),
        ValueRef::Real(number) => serde_json::Number::from_f64(number).map(Value::Number).unwrap_or(Value::Null),
        ValueRef::Text(text) => Value::String(String::from_utf8_lossy(text).into_owned()),
        ValueRef::Blob(bytes) => Value::Array(bytes.iter().map(|byte| json!(byte)).collect()),
    }
}

fn json_to_sqlite(value: Option<&Value>) -> rusqlite::types::Value {
    use rusqlite::types::Value as Sql;
    match value {
        None | Some(Value::Null) => Sql::Null,
        Some(Value::Bool(true)) => Sql::Integer(1),
        Some(Value::Bool(false)) => Sql::Integer(0),
        Some(Value::Number(number)) => {
            if let Some(integer) = number.as_i64() {
                Sql::Integer(integer)
            } else if let Some(unsigned) = number.as_u64() {
                i64::try_from(unsigned).map(Sql::Integer).unwrap_or(Sql::Real(unsigned as f64))
            } else {
                Sql::Real(number.as_f64().unwrap_or(0.0))
            }
        }
        Some(Value::String(text)) => Sql::Text(text.clone()),
        Some(other) => Sql::Text(other.to_string()),
    }
}

// Un solo archivo para pasar todo a otra PC: una línea con los datos y, detrás, las fotos y videos.
pub struct BackupService<'a> {
    db: &'a Connection,
    media_folder: PathBuf,
}

impl<'a> BackupService<'a> {
    pub fn new(db: &'a Connection, media_folder: impl Into<PathBuf>) -> Self {
        Self { db, media_folder: media_folder.into() }
    }

    fn export_tables(&self) -> Result<HashMap<String, Vec<Value>>> {
        let mut tables = HashMap::new();
        for (table, columns) in TABLES {
            let sql = format!("SELECT {} FROM {table}", columns.join(", "));
            let mut statement = self.db.prepare(&sql)?;
            let names: Vec<String> = statement.column_names().into_iter().map(|name| name.to_string()).collect();
            let rows: Vec<Value> = statement
                .query_map([], |row| {
                    let mut object = Map::new();
                    for (index, name) in names.iter().enumerate() {
                        object.insert(name.clone(), sqlite_ref_to_json(row.get_ref(index)?));
                    }
                    Ok(Value::Object(object))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            tables.insert((*table).to_string(), rows);
        }
        Ok(tables)
    }

    fn imported_bibles(&self) -> Result<Vec<SavedBible>> {
        let mut statement =
            self.db.prepare("SELECT id, code, name, language, versification FROM bibles WHERE imported_by_user = 1")?;
        let rows: Vec<(i64, String, String, String, String)> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut bibles = Vec::new();
        for (id, code, name, language, versification) in rows {
            let books = {
                let mut statement = self.db.prepare("SELECT book_no, name FROM bible_books WHERE bible_id = ?1")?;
                statement
                    .query_map(params![id], |row| Ok(SavedBibleBook { book_no: row.get(0)?, name: row.get(1)? }))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            let verses = {
                let mut statement = self.db.prepare("SELECT vid, text FROM verses WHERE bible_id = ?1")?;
                statement
                    .query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            bibles.push(SavedBible { code, name, language, versification, books, verses });
        }
        Ok(bibles)
    }

    pub fn export(&self, target: &Path) -> Result<DataCounts> {
        // Todo del mismo instante, aunque alguien edite mientras tanto: si no, la copia podría no cargarse después.
        let tx = self.db.unchecked_transaction()?;
        let tables = self.export_tables()?;
        let bibles = self.imported_bibles()?;
        let mut settings = Vec::new();
        {
            let mut statement =
                self.db.prepare("SELECT key, value_json FROM settings WHERE key IN (?1, ?2, ?3, ?4)")?;
            let rows = statement.query_map(SETTINGS, |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
            for row in rows {
                let (key, value_json) = row?;
                settings.push(json!({ "key": key, "value_json": value_json }));
            }
        }

        drop(tx);

        let mut files: Vec<Value> = Vec::new();
        let mut missing = Vec::new();
        if let Some(media_rows) = tables.get("media") {
            for row in media_rows {
                let Some(sha256) = row.get("sha256").and_then(Value::as_str) else {
                    continue;
                };
                let Some(ext) = row.get("ext").and_then(Value::as_str) else {
                    continue;
                };
                for name in [format!("{sha256}.{ext}"), format!("{sha256}.thumb.jpg")] {
                    let path = self.media_folder.join(&name);
                    if path.exists() {
                        let size = fs::metadata(&path)?.len();
                        let mut file = json!({ "name": name, "size": size });
                        if is_convertible(&name) {
                            file["sha256"] = json!(hash_file(&path)?);
                        }
                        files.push(file);
                    } else if !name.ends_with(".thumb.jpg") {
                        // La miniatura se vuelve a armar sola; el original no.
                        missing.push(js_string(row.get("original_name")));
                    }
                }
            }
        }

        let header = json!({
            "format": FORMAT,
            "version": VERSION,
            "tables": tables,
            "settings": settings,
            "files": files,
            "bibles": bibles,
        });
        // Se arma aparte: si algo falla, la copia anterior con ese nombre queda como estaba.
        let temp = with_suffix(target, ".parcial");
        let write = || -> Result<()> {
            let mut output = File::create(&temp)?;
            output.write_all(serde_json::to_string(&header)?.as_bytes())?;
            output.write_all(b"\n")?;
            for file in &files {
                let name = file.get("name").and_then(Value::as_str).unwrap_or("");
                let mut input = File::open(self.media_folder.join(name))?;
                std::io::copy(&mut input, &mut output)?;
            }
            output.sync_all()?;
            drop(output);
            Ok(fs::rename(&temp, target)?)
        };
        write().inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })?;

        Ok(DataCounts {
            songs: tables.get("songs").map(|rows| rows.len() as i64).unwrap_or(0),
            media: tables.get("media").map(|rows| rows.len() as i64).unwrap_or(0),
            themes: tables.get("themes").map(|rows| rows.len() as i64).unwrap_or(0),
            timers: tables.get("timers").map(|rows| rows.len() as i64).unwrap_or(0),
            shortcuts: tables.get("shortcuts").map(|rows| rows.len() as i64).unwrap_or(0),
            bibles: bibles.len() as i64,
            missing,
        })
    }

    fn replace_bibles(&self, conn: &Connection, bibles: &[SavedBible]) -> Result<()> {
        conn.execute("DELETE FROM bibles WHERE imported_by_user = 1", [])?;
        for bible in bibles {
            let exists: i64 =
                conn.query_row("SELECT COUNT(*) FROM bibles WHERE code = ?1", params![bible.code], |row| row.get(0))?;
            // Una con la misma sigla que una de fábrica no pisa a la de fábrica.
            if exists > 0 {
                continue;
            }
            conn.execute(
                "INSERT INTO bibles (code, name, language, versification, license_kind, imported_by_user)
                 VALUES (?1, ?2, ?3, ?4, 'user_imported', 1)",
                params![bible.code, bible.name, bible.language, bible.versification],
            )?;
            let bible_id = conn.last_insert_rowid();
            for book in &bible.books {
                conn.execute(
                    "INSERT INTO bible_books (bible_id, book_no, name) VALUES (?1, ?2, ?3)",
                    params![bible_id, book.book_no, book.name],
                )?;
            }
            for (vid, text) in &bible.verses {
                conn.execute(
                    "INSERT INTO verses (bible_id, vid, text) VALUES (?1, ?2, ?3)",
                    params![bible_id, vid, text],
                )?;
            }
        }
        Ok(())
    }

    fn replace_data(&self, header: &BackupHeader) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        self.replace_bibles(&tx, &header.bibles)?;
        tx.execute("DELETE FROM songs_fts", [])?;
        for (table, _) in TABLES.iter().rev() {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        for (table, columns) in TABLES {
            let sql = format!(
                "INSERT INTO {table} ({}) VALUES ({})",
                columns.join(", "),
                (1..=columns.len()).map(|index| format!("?{index}")).collect::<Vec<_>>().join(", ")
            );
            for row in &header.tables[*table] {
                let values: Vec<rusqlite::types::Value> =
                    columns.iter().map(|column| json_to_sqlite(row.get(*column))).collect();
                tx.execute(&sql, params_from_iter(values.iter()))?;
            }
        }
        for entry in &header.settings {
            let key = entry.get("key").and_then(Value::as_str).unwrap_or("");
            if !SETTINGS.contains(&key) {
                continue;
            }
            let value =
                entry.get("value_json").map(|value| js_string(Some(value))).unwrap_or_else(|| "undefined".into());
            tx.execute(
                "INSERT INTO settings (key, value_json) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json",
                params![key, value],
            )?;
        }
        for song in &header.tables["songs"] {
            let id = value_integer(song.get("id")).unwrap_or(0);
            let title = song.get("title").and_then(Value::as_str).unwrap_or("");
            let mut statement = tx.prepare("SELECT text FROM song_slides WHERE song_id = ?1 ORDER BY position")?;
            let lyrics: Vec<String> =
                statement.query_map(params![id], |row| row.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            drop(statement);
            tx.execute(
                "INSERT INTO songs_fts (rowid, title, lyrics) VALUES (?1, ?2, ?3)",
                params![id, title, lyrics.join("\n")],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn import(&self, source: &Path) -> Result<DataCounts> {
        let (header, start) = read_header(source)?;
        let expected: u64 = start + header.files.iter().map(|file| file.size).sum::<u64>();
        if fs::metadata(source)?.len() != expected {
            return Err(invalid());
        }

        fs::create_dir_all(&self.media_folder)?;
        let mut input = File::open(source)?;
        let mut position = start;
        for file in &header.files {
            input.seek(SeekFrom::Start(position))?;
            self.restore_file(&input, file)?;
            position += file.size;
        }

        self.replace_data(&header)?;
        self.remove_unused_files(&header)?;
        Ok(counts_from_header(&header))
    }

    // Nunca se escribe encima de un archivo bueno: se copia aparte, se comprueba y recién ahí se cambia.
    fn restore_file(&self, source: &File, DataFile { name, size, sha256 }: &DataFile) -> Result<()> {
        let target = self.media_folder.join(name);
        let captures = file_name_re().captures(name).ok_or_else(invalid)?;
        // Las copias de la 2.1.6 a la 2.1.8 no traen la huella de los videos convertidos: no se comprueban.
        let wanted = match sha256 {
            Some(sha256) => Some(sha256.as_str()),
            None if captures.get(2).is_some() || is_convertible(name) => None,
            None => captures.get(1).map(|hash| hash.as_str()),
        };
        let matches = |file: &Path| -> Result<bool> {
            Ok(match wanted {
                Some(wanted) => hash_file(file)? == wanted,
                None => true,
            })
        };
        if fs::metadata(&target).is_ok_and(|meta| meta.is_file() && meta.len() == *size) && matches(&target)? {
            return Ok(());
        }
        let temp = with_suffix(&target, ".importando");
        let write = || -> Result<()> {
            let copied = std::io::copy(&mut source.take(*size), &mut File::create(&temp)?)?;
            if copied != *size || !matches(&temp)? {
                return Err(invalid());
            }
            Ok(fs::rename(&temp, &target)?)
        };
        write().inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })
    }

    fn remove_unused_files(&self, header: &BackupHeader) -> Result<()> {
        let mut kept: HashSet<String> = header.files.iter().map(|file| file.name.clone()).collect();
        // Un medio que faltaba en la otra PC no se borra de esta, si acá está.
        for row in &header.tables["media"] {
            let sha256 = js_string(row.get("sha256"));
            kept.insert(format!("{sha256}.{}", js_string(row.get("ext"))));
            kept.insert(format!("{sha256}.thumb.jpg"));
        }
        for entry in fs::read_dir(&self.media_folder)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if file_name_re().is_match(&name) && !kept.contains(name.as_ref()) {
                // Los datos ya se reemplazaron: un video viejo que se está reproduciendo no debe dar error.
                let _ = fs::remove_file(entry.path());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::open_in_memory;
    use crate::media::MediaService;
    use crate::songs::{SongInput, SongService};
    use crate::themes::{ThemeInput, ThemeService};
    use crate::timers::{TimerInput, TimerService};
    use ceflyrics_core::theme::default_theme;
    use ceflyrics_core::timers::TimerKind;
    use tempfile::tempdir;

    struct Pc {
        db: Connection,
        folder: PathBuf,
    }

    fn new_pc(root: &Path, name: &str) -> Pc {
        let base = root.join(name);
        fs::create_dir_all(&base).unwrap();
        let db = open_in_memory().unwrap();
        let folder = base.join("media");
        let pc = Pc { db, folder };
        // Datos de ejemplo.
        let songs = SongService::new(&pc.db);
        songs
            .save(&SongInput {
                id: None,
                title: "Santo".into(),
                author: "Autor".into(),
                text: "Primera\n\nSegunda".into(),
            })
            .unwrap();
        let photo = base.join("foto.png");
        fs::write(&photo, "imagen de prueba").unwrap();
        let media = MediaService::with_thumbnail(&pc.db, &pc.folder, Box::new(|_, _| Some(b"miniatura".to_vec())));
        media.add(&[photo]).unwrap();
        media.list().unwrap();
        let themes = ThemeService::new(&pc.db);
        themes
            .save(&ThemeInput { id: None, name: "Mío".into(), theme: serde_json::to_value(default_theme()).unwrap() })
            .unwrap();
        let timers = TimerService::new(&pc.db);
        timers
            .save(&TimerInput {
                id: None,
                name: "Culto".into(),
                kind: TimerKind::Duration,
                seconds: 60,
                clock: String::new(),
                message: "Ya".into(),
            })
            .unwrap();
        pc.db.execute("INSERT INTO shortcuts (ref, position) VALUES ('song:1', 1)", []).unwrap();
        pc.db.execute("INSERT INTO settings (key, value_json) VALUES ('lan.pin', '\"123456\"')", []).unwrap();
        pc
    }

    #[test]
    fn pasa_todo_a_otra_pc_y_las_canciones_se_pueden_buscar() {
        let dir = tempdir().unwrap();
        let origin = new_pc(dir.path(), "origen");
        let target = new_pc(dir.path(), "destino");
        let target_backup = BackupService::new(&target.db, &target.folder);
        let origin_backup = BackupService::new(&origin.db, &origin.folder);
        let file = dir.path().join("copia.ceflyrics");
        let exported = origin_backup.export(&file).unwrap();
        assert_eq!(
            exported,
            DataCounts { songs: 1, media: 1, themes: 1, timers: 1, shortcuts: 1, bibles: 0, missing: vec![] }
        );
        let target_songs = SongService::new(&target.db);
        target_songs
            .save(&SongInput { id: None, title: "Se reemplaza".into(), author: "".into(), text: "Vieja".into() })
            .unwrap();
        let imported = target_backup.import(&file).unwrap();
        assert_eq!(imported, exported);
        let titles: Vec<String> = target_songs.list("").unwrap().into_iter().map(|s| s.title).collect();
        assert_eq!(titles, ["Santo"]);
        assert_eq!(target_songs.list("segunda").unwrap().len(), 1);
        assert!(target_songs.list("vieja").unwrap().is_empty());
        assert_eq!(target_songs.get(1).unwrap().unwrap().slides.len(), 2);
        let target_media = MediaService::new(&target.db, &target.folder);
        let item = target_media.list().unwrap().remove(0);
        assert_eq!(item.name, "foto.png");
        let (sha256, ext): (String, String) =
            target.db.query_row("SELECT sha256, ext FROM media", [], |row| Ok((row.get(0)?, row.get(1)?))).unwrap();
        assert_eq!(fs::read_to_string(target.folder.join(format!("{sha256}.{ext}"))).unwrap(), "imagen de prueba");
        assert!(target.folder.join(format!("{sha256}.thumb.jpg")).exists());
    }

    #[test]
    fn abre_las_copias_viejas_con_i_y_sin_biblias() {
        let dir = tempdir().unwrap();
        let origin = new_pc(dir.path(), "origen");
        let target = new_pc(dir.path(), "destino");
        let origin_backup = BackupService::new(&origin.db, &origin.folder);
        let target_backup = BackupService::new(&target.db, &target.folder);
        let file = dir.path().join("copia.ceflyrics");
        origin_backup.export(&file).unwrap();
        let bytes = fs::read(&file).unwrap();
        let end = bytes.iter().position(|byte| *byte == b'\n').unwrap();
        let mut header: Value = serde_json::from_slice(&bytes[..end]).unwrap();
        header.as_object_mut().unwrap().remove("bibles");
        header["format"] = json!("ceflirics-datos");
        let mut rewritten = serde_json::to_vec(&header).unwrap();
        rewritten.extend_from_slice(&bytes[end..]);
        fs::write(&file, rewritten).unwrap();
        let imported = target_backup.import(&file).unwrap();
        assert_eq!(imported.songs, 1);
        assert_eq!(imported.media, 1);
        assert_eq!(imported.bibles, 0);
        assert_eq!(SongService::new(&target.db).list("segunda").unwrap().len(), 1);
    }

    #[test]
    fn una_copia_a_la_que_le_falta_un_archivo_lo_avisa_y_no_borra_el_que_la_otra_pc_si_tiene() {
        let dir = tempdir().unwrap();
        let origin = new_pc(dir.path(), "origen");
        let target = new_pc(dir.path(), "destino");
        let origin_backup = BackupService::new(&origin.db, &origin.folder);
        let target_backup = BackupService::new(&target.db, &target.folder);
        let file = dir.path().join("copia.ceflyrics");
        origin_backup.export(&file).unwrap();
        target_backup.import(&file).unwrap();
        let count = || fs::read_dir(&target.folder).unwrap().count();
        let before = count();
        fs::remove_dir_all(&origin.folder).unwrap();
        fs::create_dir(&origin.folder).unwrap();
        assert_eq!(origin_backup.export(&file).unwrap().missing, ["foto.png"]);
        target_backup.import(&file).unwrap();
        assert_eq!(count(), before);
        assert!(before >= 2);
    }

    // Un botón apunta a su foto por el hash: en la otra PC sigue siendo la misma, con cualquier id.
    #[test]
    fn los_botones_de_salida_viajan_con_su_foto() {
        let dir = tempdir().unwrap();
        let origin = new_pc(dir.path(), "origen");
        let list = |pc: &Pc| MediaService::new(&pc.db, &pc.folder).list().unwrap();
        let hash = ceflyrics_core::keys::media_hash(&list(&origin)[0].url).to_string();
        let buttons = json!([{ "label": "Logo", "key": "F2", "action": "media", "media": hash }]);
        crate::settings::write_setting(&origin.db, crate::settings::KEY_BUTTONS_KEY, &buttons).unwrap();
        let file = dir.path().join("copia.ceflyrics");
        BackupService::new(&origin.db, &origin.folder).export(&file).unwrap();

        let target = new_pc(dir.path(), "destino");
        BackupService::new(&target.db, &target.folder).import(&file).unwrap();
        let saved = crate::settings::read_setting_value(&target.db, crate::settings::KEY_BUTTONS_KEY).unwrap();
        assert_eq!(saved, Some(buttons));
        let item = MediaService::new(&target.db, &target.folder).find(&hash).unwrap().unwrap();
        assert_eq!(item.name, "foto.png");
        assert!(MediaService::new(&target.db, &target.folder).find(&"0".repeat(64)).unwrap().is_none());
    }

    #[test]
    fn el_pin_y_los_celulares_no_viajan() {
        let dir = tempdir().unwrap();
        let origin = new_pc(dir.path(), "origen");
        let target = new_pc(dir.path(), "destino");
        // La PC que recibe puede tener su propio PIN: la copia no lo trae ni lo pisa.
        target.db.execute("DELETE FROM settings WHERE key = 'lan.pin'", []).unwrap();
        let file = dir.path().join("copia.ceflyrics");
        BackupService::new(&origin.db, &origin.folder).export(&file).unwrap();
        let text = String::from_utf8_lossy(&fs::read(&file).unwrap()).into_owned();
        assert!(!text.contains("123456"));
        BackupService::new(&target.db, &target.folder).import(&file).unwrap();
        let count: i64 =
            target.db.query_row("SELECT COUNT(*) FROM settings WHERE key = 'lan.pin'", [], |row| row.get(0)).unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn las_biblias_importadas_viajan_y_las_de_fabrica_no_se_tocan() {
        let dir = tempdir().unwrap();
        let origin = new_pc(dir.path(), "origen");
        let target = new_pc(dir.path(), "destino");
        target
            .db
            .execute(
                "INSERT INTO bibles (code, name, language, versification, license_kind)
                 VALUES ('RV1909', 'RV', 'es', 'kjv', 'public_domain')",
                [],
            )
            .unwrap();
        let usfm = dir.path().join("juan.usfm");
        fs::write(&usfm, "\\id JHN\n\\h Juan\n\\c 3\n\\v 16 Texto importado\n").unwrap();
        crate::bible_import::BibleImporter::new(&origin.db).import(&[&usfm], "MIA", "Mía").unwrap();

        let file = dir.path().join("copia.ceflyrics");
        let exported = BackupService::new(&origin.db, &origin.folder).export(&file).unwrap();
        assert_eq!(exported.bibles, 1);
        BackupService::new(&target.db, &target.folder).import(&file).unwrap();
        let bible = crate::bible::BibleService::new(&target.db);
        let mut codes: Vec<String> = bible.list().unwrap().into_iter().map(|bible| bible.code).collect();
        codes.sort();
        assert_eq!(codes, ["MIA", "RV1909"]);
        assert_eq!(bible.verse("MIA", 43_003_016).unwrap().unwrap().text, "Texto importado");
        match bible.search("MIA", "importado").unwrap() {
            crate::bible::BibleSearchResult::Text { verses, .. } => assert_eq!(verses.len(), 1),
            other => panic!("resultado inesperado: {other:?}"),
        }
    }

    #[test]
    fn una_copia_danada_no_toca_el_archivo_bueno_ni_deja_restos() {
        let dir = tempdir().unwrap();
        let origin = new_pc(dir.path(), "origen");
        let target = new_pc(dir.path(), "destino");
        let file = dir.path().join("copia.ceflyrics");
        BackupService::new(&origin.db, &origin.folder).export(&file).unwrap();
        let backup = BackupService::new(&target.db, &target.folder);
        backup.import(&file).unwrap();
        let names = || {
            let mut names: Vec<_> = fs::read_dir(&target.folder).unwrap().map(|e| e.unwrap().file_name()).collect();
            names.sort();
            names
        };
        let before = names();
        let sha256: String = target.db.query_row("SELECT sha256 FROM media", [], |row| row.get(0)).unwrap();
        let photo = target.folder.join(format!("{sha256}.png"));

        // Mismo tamaño y otros bytes en la foto.
        let damaged = fs::read_to_string(&file).unwrap().replace("imagen de prueba", "imagen rota!!!!!");
        fs::write(&file, damaged).unwrap();
        fs::write(&photo, "corto").unwrap();
        assert!(backup.import(&file).unwrap_err().to_string().contains("no es una copia"));
        assert_eq!(fs::read_to_string(&photo).unwrap(), "corto");

        // El archivo bueno ya está: no se vuelve a escribir.
        fs::write(&photo, "imagen de prueba").unwrap();
        backup.import(&file).unwrap();
        assert_eq!(fs::read_to_string(&photo).unwrap(), "imagen de prueba");
        assert_eq!(names(), before);
    }

    #[test]
    fn un_video_convertido_danado_se_rechaza_y_las_copias_viejas_se_aceptan() {
        let dir = tempdir().unwrap();
        let origin = new_pc(dir.path(), "origen");
        let target = new_pc(dir.path(), "destino");
        let video = dir.path().join("clip.mp4");
        fs::write(&video, "original").unwrap();
        MediaService::new(&origin.db, &origin.folder).add(&[video]).unwrap();
        // Convertido: mismo nombre de huella, otro contenido.
        let sha256: String =
            origin.db.query_row("SELECT sha256 FROM media WHERE kind = 'video'", [], |row| row.get(0)).unwrap();
        fs::write(origin.folder.join(format!("{sha256}.mp4")), "convertido").unwrap();
        let file = dir.path().join("copia.ceflyrics");
        BackupService::new(&origin.db, &origin.folder).export(&file).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let backup = BackupService::new(&target.db, &target.folder);

        fs::write(&file, text.replace("convertido", "estropeado")).unwrap();
        assert!(backup.import(&file).unwrap_err().to_string().contains("no es una copia"));

        let without_hash = Regex::new(r#","sha256":"[0-9a-f]{64}","size":10"#).unwrap();
        assert!(without_hash.is_match(&text));
        fs::write(&file, without_hash.replace(&text, r#","size":10"#).as_ref()).unwrap();
        assert_eq!(backup.import(&file).unwrap().media, 2);
        assert_eq!(fs::read_to_string(target.folder.join(format!("{sha256}.mp4"))).unwrap(), "convertido");
    }

    #[test]
    fn si_falla_la_exportacion_la_copia_anterior_queda_como_estaba() {
        let dir = tempdir().unwrap();
        let origin = new_pc(dir.path(), "origen");
        let backup = BackupService::new(&origin.db, &origin.folder);
        let file = dir.path().join("copia.ceflyrics");
        backup.export(&file).unwrap();
        let good = fs::read(&file).unwrap();
        // Un archivo que no se puede leer: en su lugar hay una carpeta.
        let sha256: String = origin.db.query_row("SELECT sha256 FROM media", [], |row| row.get(0)).unwrap();
        let photo = origin.folder.join(format!("{sha256}.png"));
        fs::remove_file(&photo).unwrap();
        fs::create_dir(&photo).unwrap();
        assert!(backup.export(&file).is_err());
        assert_eq!(fs::read(&file).unwrap(), good);
        assert!(!dir.path().join("copia.ceflyrics.parcial").exists());
    }

    #[test]
    fn rechaza_lo_que_no_es_una_copia_y_los_datos_quedan_igual() {
        let dir = tempdir().unwrap();
        let target = new_pc(dir.path(), "destino");
        let backup = BackupService::new(&target.db, &target.folder);
        let songs = SongService::new(&target.db);
        // Limpiar lo de ejemplo y dejar una canción distinguible.
        target.db.execute("DELETE FROM songs", []).unwrap();
        target.db.execute("DELETE FROM songs_fts", []).unwrap();
        songs
            .save(&SongInput { id: None, title: "Sigue acá".into(), author: "".into(), text: "Letra".into() })
            .unwrap();
        let base = |changes: Value| {
            let mut header = json!({
                "format": "ceflyrics-datos",
                "version": 1,
                "tables": {"songs": [], "song_slides": [], "media": [], "themes": [], "timers": [], "shortcuts": []},
                "settings": [],
                "files": [],
            });
            if let Value::Object(changes) = changes {
                for (key, value) in changes {
                    header[key] = value;
                }
            }
            format!("{header}\n")
        };
        let mut contents = vec![
            "cualquier cosa\n".to_string(),
            "sin salto de línea".to_string(),
            format!("{}\n", json!({"format": "otro", "version": 1})),
            format!("{}\n", json!({"format": "ceflyrics-datos", "version": 99})),
            base(json!({"tables": {}})),
            format!("{}x", base(json!({"files": [{"name": "../../malicioso.exe", "size": 1}]}))),
            format!("{}x", base(json!({"files": [{"name": format!("{}.png", "a".repeat(64)), "size": 100}]}))),
            format!("{}x", base(json!({"files": [{"name": format!("{}.png", "a".repeat(64)), "size": 1}]}))),
        ];
        let bad = dir.path().join("malo.ceflyrics");
        for content in contents.drain(..) {
            fs::write(&bad, content).unwrap();
            let error = backup.import(&bad).unwrap_err().to_string();
            assert!(error.contains("no es una copia"), "{error}");
        }
        let titles: Vec<String> = songs.list("").unwrap().into_iter().map(|s| s.title).collect();
        assert_eq!(titles, ["Sigue acá"]);
        assert!(!dir.path().join("malicioso.exe").exists());
    }
}
