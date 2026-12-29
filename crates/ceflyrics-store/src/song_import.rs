//! Importar y exportar canciones: TXT, OpenLyrics (XML) y JSON de Holyrics.
//! Port de `src/main/song-import.ts`.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::LazyLock;

use ceflyrics_core::song_text::{parse_song_text, to_song_text};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

pub use ceflyrics_core::api::{ImportResult, RejectedImport};

use crate::Result;
use crate::songs::{SongInput, SongService};

pub const SONG_EXTENSIONS: [&str; 3] = ["txt", "xml", "json"];

const MAX_FILE: u64 = 2 * 1024 * 1024;
// Un JSON de Holyrics trae todas las canciones juntas, así que puede pesar bastante más.
pub(crate) const MAX_JSON: u64 = 50 * 1024 * 1024;

// Los TXT hechos en Windows suelen venir en la codificación vieja: los acentos saldrían rotos.
pub fn decode_text(data: &[u8]) -> String {
    if data.starts_with(&[0xff, 0xfe]) {
        let (text, _, _) = encoding_rs::UTF_16LE.decode(data);
        text.trim_start_matches('\u{feff}').to_string()
    } else if let Ok(text) = std::str::from_utf8(data) {
        text.strip_prefix('\u{feff}').unwrap_or(text).to_string()
    } else {
        let (text, _, _) = encoding_rs::WINDOWS_1252.decode(data);
        text.into_owned()
    }
}

fn entities() -> &'static std::collections::HashMap<&'static str, &'static str> {
    static ENTITIES: LazyLock<std::collections::HashMap<&'static str, &'static str>> = LazyLock::new(|| {
        std::collections::HashMap::from([("lt", "<"), ("gt", ">"), ("quot", "\""), ("apos", "'"), ("amp", "&")])
    });
    &ENTITIES
}

pub fn decode_xml(text: &str) -> String {
    static ENTITY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)&(?:#(\d+)|#x([0-9a-f]+)|(lt|gt|quot|apos|amp));").unwrap());
    let mut output = String::with_capacity(text.len());
    let mut last = 0;
    for captures in ENTITY.captures_iter(text) {
        let whole = captures.get(0).unwrap();
        output.push_str(&text[last..whole.start()]);
        let replacement: Option<String> = if let Some(decimal) = captures.get(1) {
            decimal.as_str().parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string())
        } else if let Some(hex) = captures.get(2) {
            u32::from_str_radix(hex.as_str(), 16).ok().and_then(char::from_u32).map(|c| c.to_string())
        } else {
            captures
                .get(3)
                .map(|name| entities().get(name.as_str().to_lowercase().as_str()).copied().unwrap_or("").to_string())
        };
        // Si el código no es un carácter válido, JS lanzaría RangeError; acá se deja igual.
        match replacement {
            Some(value) => output.push_str(&value),
            None => output.push_str(whole.as_str()),
        }
        last = whole.end();
    }
    output.push_str(&text[last..]);
    output
}

fn strip_tags(text: &str) -> String {
    static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    TAGS.replace_all(text, "").into_owned()
}

fn section_label(name: &str) -> String {
    static START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^([a-z])([0-9]*)").unwrap());
    let Some(captures) = START.captures(name) else {
        return String::new();
    };
    let letter = captures.get(1).map(|m| m.as_str().to_lowercase()).unwrap_or_default();
    let number = captures.get(2).map(|m| m.as_str()).unwrap_or("");
    let section = match letter.as_str() {
        "v" => "Verso",
        "c" => "Coro",
        "b" => "Puente",
        "p" => "Precoro",
        "i" => "Intro",
        "e" => "Final",
        _ => return String::new(),
    };
    if number.is_empty() { section.to_string() } else { format!("{section} {number}") }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongDraft {
    pub title: String,
    pub author: String,
    pub text: String,
}

// OpenLyrics es el formato abierto de letras, el que usa OpenLP entre otros.
pub fn parse_open_lyrics(xml: &str) -> std::result::Result<SongDraft, String> {
    static SONG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<song\b").unwrap());
    if !SONG.is_match(xml) {
        return Err("no es un archivo OpenLyrics".into());
    }
    static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<title\b[^>]*>([\s\S]*?)</title>").unwrap());
    let title = TITLE.captures(xml).map(|captures| captures.get(1).map(|m| m.as_str()).unwrap_or(""));
    static AUTHOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<author\b[^>]*>([\s\S]*?)</author>").unwrap());
    let authors: Vec<String> = AUTHOR
        .captures_iter(xml)
        .map(|captures| decode_xml(&strip_tags(captures.get(1).map(|m| m.as_str()).unwrap_or(""))).trim().to_string())
        .collect();
    static VERSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<verse\b([^>]*)>([\s\S]*?)</verse>").unwrap());
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\bname="([^"]*)""#).unwrap());
    static LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<lines\b[^>]*>([\s\S]*?)</lines>").unwrap());
    static COMMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<comment\b[^>]*>[\s\S]*?</comment>").unwrap());
    static BR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<br\s*/?>").unwrap());
    let mut blocks: Vec<String> = Vec::new();
    for captures in VERSE.captures_iter(xml) {
        let attributes = captures.get(1).map(|m| m.as_str()).unwrap_or("");
        let name = NAME.captures(attributes).and_then(|c| c.get(1)).map(|m| m.as_str()).unwrap_or("");
        let label = section_label(name);
        let body = captures.get(2).map(|m| m.as_str()).unwrap_or("");
        let mut lines: Vec<String> = Vec::new();
        for line_captures in LINES.captures_iter(body) {
            let raw = line_captures.get(1).map(|m| m.as_str()).unwrap_or("");
            let without_comments = COMMENT.replace_all(raw, "");
            let with_breaks = BR.replace_all(&without_comments, "\n");
            let decoded = decode_xml(&strip_tags(&with_breaks));
            for line in decoded.split('\n') {
                let line = line.trim();
                if !line.is_empty() {
                    lines.push(line.to_string());
                }
            }
        }
        if !lines.is_empty() {
            let mut block = Vec::new();
            if !label.is_empty() {
                block.push(label);
            }
            block.extend(lines);
            blocks.push(block.join("\n"));
        }
    }
    let Some(title) = title else {
        return Err("no tiene título o letra".into());
    };
    let clean_title = decode_xml(&strip_tags(title)).trim().to_string();
    if clean_title.is_empty() || blocks.is_empty() {
        return Err("no tiene título o letra".into());
    }
    Ok(SongDraft { title: clean_title, author: authors.join(", "), text: blocks.join("\n\n") })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongEntry {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song: Option<SongDraft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl SongEntry {
    fn ok(name: String, song: SongDraft) -> Self {
        Self { name, song: Some(song), error: None }
    }

    fn err(name: String, error: impl Into<String>) -> Self {
        Self { name, song: None, error: Some(error.into()) }
    }
}

fn as_text(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).unwrap_or("")
}

// Solo se usa la descripción de la estrofa si el programa la reconoce como etiqueta ("Coro", "Verso 2").
fn holyrics_label(description: &str) -> String {
    let label = description.trim();
    if label.is_empty() {
        return String::new();
    }
    let slides = parse_song_text(&format!("{label}\nx"));
    if slides.first().is_some_and(|slide| slide.text == "x") { label.to_string() } else { String::new() }
}

fn holyrics_song(item: &Value) -> std::result::Result<SongDraft, String> {
    let Some(song) = item.as_object() else {
        return Err("no es una canción".into());
    };
    let title = as_text(song.get("title")).trim().to_string();
    let lyrics = match song.get("lyrics") {
        Some(Value::Object(map)) => Some(map),
        _ => None,
    };
    // El archivo exportado las trae en "lyrics.paragraphs"; Holyrics abierto las contesta en "slides".
    let paragraphs: &[Value] = lyrics
        .and_then(|lyrics| lyrics.get("paragraphs"))
        .or_else(|| song.get("slides"))
        .and_then(Value::as_array)
        .map(|paragraphs| paragraphs.as_slice())
        .unwrap_or(&[]);
    let mut blocks: Vec<String> = Vec::new();
    for paragraph in paragraphs {
        let paragraph = paragraph.as_object();
        let text = as_text(paragraph.and_then(|p| p.get("text")));
        let description = as_text(paragraph.and_then(|p| p.get("description").or_else(|| p.get("slide_description"))));
        let lines: Vec<String> = text
            .replace('\r', "")
            .split('\n')
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(|line| line.to_string())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let label = holyrics_label(description);
        let mut block: Vec<String> = Vec::new();
        if !label.is_empty() {
            block.push(label);
        }
        block.extend(lines);
        blocks.push(block.join("\n"));
    }
    let text = if blocks.is_empty() {
        as_text(lyrics.and_then(|lyrics| lyrics.get("full_text"))).replace('\r', "").trim().to_string()
    } else {
        blocks.join("\n\n")
    };
    if title.is_empty() || text.is_empty() {
        return Err("no tiene título o letra".into());
    }
    let author_raw = as_text(song.get("author"));
    let author_source = if author_raw.is_empty() { as_text(song.get("artist")) } else { author_raw };
    Ok(SongDraft { title, author: author_source.trim().to_string(), text })
}

// El archivo que exporta Holyrics es una lista de canciones, cada una con sus estrofas en "lyrics.paragraphs".
pub fn parse_holyrics_json(json: &str) -> std::result::Result<Vec<SongEntry>, String> {
    let cleaned = json.strip_prefix('\u{feff}').unwrap_or(json);
    let data: Value = serde_json::from_str(cleaned).map_err(|_| "no es un archivo JSON válido".to_string())?;
    let list: Vec<&Value> = match &data {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    let looks_like_holyrics =
        list.iter().any(|item| item.as_object().is_some_and(|object| object.contains_key("lyrics")));
    if !looks_like_holyrics {
        return Err("no es una exportación de canciones de Holyrics".into());
    }
    Ok(holyrics_entries(&list))
}

pub fn holyrics_entries(list: &[&Value]) -> Vec<SongEntry> {
    list.iter()
        .enumerate()
        .map(|(index, item)| {
            let title = as_text(item.as_object().and_then(|object| object.get("title"))).trim();
            let name = if title.is_empty() { format!("Canción {}", index + 1) } else { title.to_string() };
            match holyrics_song(item) {
                Ok(song) => SongEntry::ok(name, song),
                Err(error) => SongEntry::err(name, error),
            }
        })
        .collect()
}

pub fn file_name_for(title: &str) -> String {
    // Windows reserva estos nombres para aparatos, aun con extensión.
    static RESERVED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(con|prn|aux|nul|com\d|lpt\d) *(\.|$)").unwrap());
    let clean: String = title
        .chars()
        .filter(|ch| !matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !ch.is_control())
        .collect();
    // Un nombre de más de 255 no se puede crear; 100 deja lugar a la carpeta y al número de copia.
    let short: String = clean.trim().chars().take(100).collect();
    let short = short.trim_end_matches(['.', ' ']);
    let short = if short.is_empty() { "Canción" } else { short };
    if RESERVED.is_match(short) { format!("_{short}") } else { short.to_string() }
}

// Nunca pisa un archivo distinto que ya estaba en la carpeta: prueba con (2), (3)…
fn write_new(folder: &Path, name: &str, content: &str) -> Result<()> {
    for copy in 1.. {
        let file = folder.join(if copy == 1 { format!("{name}.txt") } else { format!("{name} ({copy}).txt") });
        match fs::File::create_new(&file) {
            Ok(mut output) => return Ok(output.write_all(content.as_bytes())?),
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => return Err(error.into()),
            Err(_) if fs::read_to_string(&file).is_ok_and(|text| text == content) => return Ok(()),
            Err(_) => {}
        }
    }
    unreachable!("siempre hay otro número")
}

// Sin tildes, mayúsculas ni signos: "¡Cuán Grande!" y "cuan grande" son la misma canción.
// La ñ queda como n: alcanza para comparar.
fn song_key(text: &str) -> String {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{M}").unwrap());
    static SIGNS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").unwrap());
    let plain: String = text.nfd().collect();
    let lower = MARKS.replace_all(&plain, "").to_lowercase();
    SIGNS.replace_all(&lower, " ").trim().to_string()
}

fn basename(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

fn extension(path: &Path) -> String {
    path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub struct SongImporter<'a> {
    songs: &'a SongService<'a>,
}

impl<'a> SongImporter<'a> {
    pub fn new(songs: &'a SongService<'a>) -> Self {
        Self { songs }
    }

    fn read(&self, file: &Path) -> std::result::Result<Vec<SongEntry>, String> {
        let name = basename(file);
        let ext = extension(file);
        let is_json = ext == "json";
        let data = fs::read(file).map_err(|error| error.to_string())?;
        let limit = if is_json { MAX_JSON } else { MAX_FILE };
        if data.len() as u64 > limit {
            return Err("es demasiado grande".into());
        }
        let text = decode_text(&data);
        if is_json {
            return Ok(parse_holyrics_json(&text)?
                .into_iter()
                .map(|entry| SongEntry { name: format!("{name}: {}", entry.name), ..entry })
                .collect());
        }
        if ext == "xml" {
            return Ok(vec![SongEntry::ok(name, parse_open_lyrics(&text)?)]);
        }
        let title = file.file_stem().map(|stem| stem.to_string_lossy().trim().to_string()).unwrap_or_default();
        Ok(vec![SongEntry::ok(name, SongDraft { title, author: String::new(), text })])
    }

    pub fn import(&self, files: &[impl AsRef<Path>]) -> Result<ImportResult> {
        self.add(self.read_all(files), true)
    }

    /// Lo mismo que importar, pero sin guardar: cuántas entrarían y cuántas ya están.
    pub fn check(&self, files: &[impl AsRef<Path>]) -> Result<ImportResult> {
        self.add(self.read_all(files), false)
    }

    pub fn import_entries(&self, entries: Vec<SongEntry>) -> Result<ImportResult> {
        self.add(entries, true)
    }

    fn read_all(&self, files: &[impl AsRef<Path>]) -> Vec<SongEntry> {
        let read = |file: &Path| self.read(file).unwrap_or_else(|reason| vec![SongEntry::err(basename(file), reason)]);
        files.iter().flat_map(|file| read(file.as_ref())).collect()
    }

    fn add(&self, entries: Vec<SongEntry>, save: bool) -> Result<ImportResult> {
        let mut titles: HashSet<String> = self.songs.all()?.iter().map(|song| song_key(&song.title)).collect();
        let mut lyrics: HashSet<String> = self.songs.all_lyrics()?.iter().map(|text| song_key(text)).collect();
        let mut result = ImportResult { repeated: Some(0), ..Default::default() };
        for entry in entries {
            let Some(song) = entry.song else {
                result.rejected.push(RejectedImport {
                    name: entry.name,
                    reason: entry.error.unwrap_or_else(|| "no se pudo leer".into()),
                });
                continue;
            };
            // Repetida si ya hay una con el mismo título o con la misma letra, también dentro de lo que se importa.
            let title = song_key(&song.title);
            let slides = parse_song_text(&song.text);
            let text = song_key(&slides.iter().map(|slide| slide.text.as_str()).collect::<Vec<_>>().join("\n"));
            if titles.contains(&title) || (!text.is_empty() && lyrics.contains(&text)) {
                result.repeated = result.repeated.map(|count| count + 1);
                continue;
            }
            // Una canción vacía o rota no puede frenar a las demás del mismo archivo.
            let input = SongInput { id: None, title: song.title, author: song.author, text: song.text };
            let saved = if save { self.songs.save(&input).map(drop) } else { Ok(()) };
            match saved {
                Ok(()) => {
                    titles.insert(title);
                    if !text.is_empty() {
                        lyrics.insert(text);
                    }
                    result.added += 1;
                }
                Err(error) => result.rejected.push(RejectedImport { name: entry.name, reason: error.to_string() }),
            }
        }
        Ok(result)
    }

    // Una canción por archivo, en el mismo formato con el que se escribe la letra.
    pub fn export(&self, folder: &Path) -> Result<usize> {
        fs::create_dir_all(folder)?;
        let summaries = self.songs.all()?;
        for summary in &summaries {
            if let Some(song) = self.songs.get(summary.id)? {
                write_new(folder, &file_name_for(&summary.title), &to_song_text(&song.slides))?;
            }
        }
        Ok(summaries.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // La lista de la pantalla corta en 300; importar y exportar no pueden cortar.
    #[test]
    fn mas_de_300_canciones_no_se_duplican_ni_se_cortan() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::database::open_in_memory().unwrap();
        let songs = SongService::new(&db);
        let importer = SongImporter::new(&songs);
        let before = songs.all().unwrap().len();
        let list: Vec<Value> = (0..450)
            .map(|index| {
                serde_json::json!({"id": index, "title": format!("Canción {index:03}"),
                    "lyrics": {"paragraphs": [{"description": "", "text": format!("Letra {index}")}]}})
            })
            .collect();
        let file = dir.path().join("holyrics.json");
        fs::write(&file, serde_json::to_string(&list).unwrap()).unwrap();
        assert_eq!(importer.import(&[&file]).unwrap().added, 450);
        let again = importer.import(&[&file]).unwrap();
        assert_eq!(again, ImportResult { added: 0, rejected: vec![], repeated: Some(450) });
        let folder = dir.path().join("exportadas");
        assert_eq!(importer.export(&folder).unwrap(), before + 450);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), before + 450);
    }

    #[test]
    fn exportar_no_pisa_archivos_ajenos_no_duplica_y_usa_nombres_que_windows_acepta() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::database::open_in_memory().unwrap();
        let songs = SongService::new(&db);
        let long = "a".repeat(300);
        for (title, text) in [("Santo", "Letra nueva"), ("CON", "Otra"), (long.as_str(), "Larga")] {
            songs.save(&SongInput { id: None, title: title.into(), author: String::new(), text: text.into() }).unwrap();
        }
        fs::write(dir.path().join("Santo.txt"), "archivo del usuario").unwrap();
        let importer = SongImporter::new(&songs);
        importer.export(dir.path()).unwrap();
        importer.export(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join("Santo.txt")).unwrap(), "archivo del usuario");
        let mut names: Vec<String> =
            fs::read_dir(dir.path()).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["Santo (2).txt", "Santo.txt", "_CON.txt", &format!("{}.txt", "a".repeat(100))]);
    }

    #[test]
    fn saltea_las_repetidas_por_titulo_o_por_letra() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::database::open_in_memory().unwrap();
        let songs = SongService::new(&db);
        songs
            .save(&SongInput {
                id: None,
                title: "Cuán grande es Él".into(),
                author: String::new(),
                text: "Primera estrofa\n\nCoro\nSegunda parte".into(),
            })
            .unwrap();
        let before = songs.all().unwrap().len();
        let one = |title: &str, texts: &[(&str, &str)]| {
            let paragraphs: Vec<Value> =
                texts.iter().map(|(d, t)| serde_json::json!({"description": d, "text": t})).collect();
            serde_json::json!({"title": title, "lyrics": {"paragraphs": paragraphs}})
        };
        let list = serde_json::json!([
            one("¡Cuan Grande es El!", &[("", "Otra letra")]),
            one("Otro nombre", &[("", "Primera estrofa"), ("Coro", "Segunda parte")]),
            one("Nueva", &[("", "Letra nueva")]),
            one("nueva", &[("", "Letra distinta")]),
        ]);
        let file = dir.path().join("holyrics.json");
        fs::write(&file, list.to_string()).unwrap();
        let result = SongImporter::new(&songs).import(&[&file]).unwrap();
        assert_eq!(result, ImportResult { added: 1, rejected: vec![], repeated: Some(3) });
        assert_eq!(songs.all().unwrap().len(), before + 1);
    }

    #[test]
    fn codificacion_de_los_txt() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFCoraz\xC3\xB3n"), "Corazón");
        assert_eq!(decode_text(b"Coraz\xF3n"), "Corazón");
    }

    #[test]
    fn etiquetas_cortas() {
        let slides = parse_song_text("V1\nUno\n\nC\nCoro\n\nP\nPuente\n\nV2\nDos");
        let pairs: Vec<(&str, &str)> = slides.iter().map(|slide| (slide.label.as_str(), slide.text.as_str())).collect();
        assert_eq!(pairs, [("V1", "Uno"), ("C", "Coro"), ("P", "Puente"), ("V2", "Dos")]);
        assert_eq!(parse_song_text("Cristo vive")[0].text, "Cristo vive");
    }

    #[test]
    fn openlyrics_saca_titulo_autores_y_letra() {
        let song = r#"<?xml version="1.0"?>
    <song xmlns="http://openlyrics.info/namespace/2009/song" version="0.9">
      <properties>
        <titles><title>Sublime &amp; santo</title><title>Otro título</title></titles>
        <authors><author>Ana</author><author type="words">Juan</author></authors>
      </properties>
      <lyrics>
        <verse name="v1"><lines>Primera <chord name="G"/>línea<br/>Segunda<comment>solo piano</comment></lines></verse>
        <verse name="c"><lines>El coro</lines></verse>
      </lyrics>
    </song>"#;
        assert_eq!(
            parse_open_lyrics(song).unwrap(),
            SongDraft {
                title: "Sublime & santo".into(),
                author: "Ana, Juan".into(),
                text: "Verso 1\nPrimera línea\nSegunda\n\nCoro\nEl coro".into()
            }
        );
        assert!(parse_open_lyrics("<html></html>").unwrap_err().contains("no es un archivo OpenLyrics"));
        assert!(parse_open_lyrics("<song><title>Solo título</title></song>").unwrap_err().contains("no tiene"));
    }

    #[test]
    fn holyrics_saca_una_diapositiva_por_estrofa() {
        let paragraph = |text: &str, description: &str| serde_json::json!({"number": 1, "description": description, "text": text, "translations": null});
        let file = serde_json::json!([
            {
                "id": 1, "title": "404 - No hay Dios ", "artist": "Iglesia", "author": "",
                "lyrics": {
                    "full_text": "no se usa",
                    "paragraphs": [paragraph("Primera línea \r\nSegunda\n\n", ""), paragraph("El coro", "Coro"), paragraph("Tercera", "Solo piano")]
                }
            },
            {"id": 2, "title": "Sin estrofas", "author": "Ana", "lyrics": {"full_text": "Uno\n\nDos", "paragraphs": []}},
            {"id": 3, "title": "", "lyrics": {"full_text": "Sin título", "paragraphs": []}}
        ]);
        let entries = parse_holyrics_json(&format!("\u{feff}{}", serde_json::to_string(&file).unwrap())).unwrap();
        assert_eq!(
            entries[0],
            SongEntry::ok(
                "404 - No hay Dios".into(),
                SongDraft {
                    title: "404 - No hay Dios".into(),
                    author: "Iglesia".into(),
                    text: "Primera línea\nSegunda\n\nCoro\nEl coro\n\nTercera".into()
                }
            )
        );
        let labels: Vec<String> =
            parse_song_text(entries[0].song.as_ref().unwrap().text.as_str()).into_iter().map(|s| s.label).collect();
        assert_eq!(labels, ["V1", "C", "V2"]);
        assert_eq!(
            entries[1].song,
            Some(SongDraft { title: "Sin estrofas".into(), author: "Ana".into(), text: "Uno\n\nDos".into() })
        );
        assert_eq!(entries[2], SongEntry::err("Canción 3".into(), "no tiene título o letra"));
        assert!(parse_holyrics_json("{roto").unwrap_err().contains("no es un archivo JSON válido"));
        assert!(parse_holyrics_json("[{\"nombre\": \"x\"}]").unwrap_err().contains("no es una exportación"));
    }
}
