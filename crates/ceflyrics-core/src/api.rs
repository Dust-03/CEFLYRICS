//! Lo que viaja entre el programa y sus pantallas. Lo usan los dos lados, así que un cambio de un lado
//! que el otro no acompañe no compila. Port de `src/shared/api.ts`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::song_text::SongSlide;
use crate::state::{MediaKind, Slide, SlideMedia};
use crate::timers::TimerKind;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

/// La versión nueva que se le ofrece a quien opera, y por dónde va.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Update {
    pub version: String,
    /// Lo que trae, un renglón por novedad.
    pub notes: Vec<String>,
    pub stage: UpdateStage,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateStage {
    Offered,
    /// El porcentaje bajado.
    Downloading(f64),
    Ready,
    Failed,
}

// La resolución es la real de la salida, en píxeles; en cero si está cerrada.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputInfo {
    pub open: bool,
    pub fullscreen: bool,
    pub displays: usize,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BibleInfo {
    pub code: String,
    pub name: String,
    pub language: String,
    pub imported: bool,
    /// Con la que abre el programa. Va primera en la lista.
    #[serde(default)]
    pub favorite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BibleBook {
    pub book: i64,
    pub name: String,
    pub chapters: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BibleVerse {
    pub vid: i64,
    pub text: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum BibleSearchResult {
    Reference {
        book: i64,
        chapter: i64,
        verses: Vec<BibleVerse>,
    },
    Text {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        book: Option<i64>,
        verses: Vec<BibleVerse>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongSummary {
    pub id: i64,
    pub title: String,
    pub author: String,
    /// Al buscar, el pedazo de la letra donde aparece.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Song {
    pub id: i64,
    pub title: String,
    pub author: String,
    pub slides: Vec<SongSlide>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongInput {
    #[serde(default)]
    pub id: Option<i64>,
    pub title: String,
    #[serde(default)]
    pub author: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: i64,
    pub kind: MediaKind,
    pub name: String,
    pub size: i64,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumb: Option<String>,
    // Se está pasando a un formato que reproduzca cualquier tele.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub converting: bool,
}

pub fn media_slide(item: &MediaItem, loop_: bool) -> Slide {
    let media = SlideMedia { kind: item.kind, url: item.url.clone(), loop_, thumb: item.thumb.clone() };
    Slide { body: String::new(), title: item.name.clone(), theme: None, media: Some(media) }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaAddResult {
    pub added: i64,
    pub rejected: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeAssignment {
    pub song: String,
    pub bible: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeInput {
    #[serde(default)]
    pub id: Option<Value>,
    pub name: String,
    pub theme: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimerInput {
    #[serde(default)]
    pub id: Option<i64>,
    pub name: String,
    pub kind: TimerKind,
    #[serde(default)]
    pub seconds: i64,
    #[serde(default)]
    pub clock: String,
    #[serde(default)]
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShortcutKind {
    Verse,
    Song,
    Media,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortcut {
    pub id: i64,
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: ShortcutKind,
    pub title: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataCounts {
    pub songs: i64,
    pub media: i64,
    pub themes: i64,
    pub timers: i64,
    pub shortcuts: i64,
    pub bibles: i64,
    // Solo al exportar: fotos y videos que no están en la carpeta y quedaron fuera de la copia.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

/// La copia que se hace sola una vez por semana.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoBackup {
    pub on: bool,
    pub folder: String,
    /// El día de la última, si hay alguna.
    pub last: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectedImport {
    pub name: String,
    pub reason: String,
}

/// De qué son los archivos de canciones que se encontraron en el disco.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SongFileKind {
    Holyrics,
    OpenLyrics,
    Text,
}

/// Archivos del mismo tipo en una carpeta. `new` y `repeated` son canciones, no archivos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundSongs {
    pub folder: String,
    pub kind: SongFileKind,
    pub files: Vec<String>,
    pub new: i64,
    pub repeated: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SongSearch {
    pub found: Vec<FoundSongs>,
    /// Falso si se acabó el tiempo antes de mirar todo.
    pub complete: bool,
    /// Parece que Holyrics está en esta PC.
    pub holyrics: bool,
}

// repeated: las canciones que ya estaban, que se saltean sin cargarlas. Las biblias no lo usan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportResult {
    pub added: i64,
    pub rejected: Vec<RejectedImport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeated: Option<i64>,
}
