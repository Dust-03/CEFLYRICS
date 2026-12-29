//! Capa de datos y servicios de CEFLYRICS en Rust: SQLite (con FTS5), canciones, estilos,
//! temporizadores y Biblia. Port de `src/main/{db,settings,songs,themes,timers,bible,media,backup}`.

use thiserror::Error;

pub mod backup;
pub mod bible;
pub mod bible_import;
pub mod books;
pub mod conversion;
pub mod database;
pub mod media;
pub mod migrations;
pub mod settings;
pub mod shortcuts;
pub mod song_import;
pub mod song_search;
pub mod songs;
pub mod themes;
pub mod timers;
pub mod usfm;
pub mod video;
pub mod xml_bible;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Message(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;
