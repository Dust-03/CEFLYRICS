//! Núcleo de dominio de CEFLYRICS, portado de `src/shared/*` del proyecto original
//! (Electron + TypeScript + Svelte) a Rust.
//!
//! Todo lo que hay acá es puro y no depende de Electron, de SQLite ni de la red.

pub mod api;
pub mod bible_groups;
pub mod keys;
pub mod lan;
pub mod media;
pub mod reference;
pub mod song_text;
pub mod state;
pub mod theme;
pub mod timers;
pub mod util;
pub mod verse_parts;
pub mod vid;
