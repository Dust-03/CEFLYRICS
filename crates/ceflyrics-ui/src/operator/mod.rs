//! La consola del operador.

mod bible;
mod data_request;
mod keys;
mod media;
mod shell;
mod shortcuts;
mod songs;
mod styles;
mod timers;
mod title_bar;
mod transfer;
mod transmission;

use std::collections::HashSet;

use ceflyrics_core::api::{MediaItem, Shortcut, ShortcutKind, ThemeAssignment};
use ceflyrics_core::state::{Action, OnAirState, Slide};
use ceflyrics_core::theme::{ThemeEntry, factory_themes};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use crate::bridge;
use crate::common::media_slide;
pub use shell::{App, is_live, mode_of};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemKind {
    Bible,
    Song,
    Text,
    Media,
}

/// Lo que espera en la vista previa. `kind` decide qué estilo lleva; `key` identifica lo que está al aire
/// dentro de cada panel.
#[derive(Clone, PartialEq)]
pub struct PreviewItem {
    pub kind: ItemKind,
    pub key: Option<String>,
    pub slide: Slide,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Bible,
    Songs,
    Media,
    Shortcuts,
    Timers,
    Text,
    Transmission,
    Settings,
}

/// Lo que comparten los paneles.
#[derive(Clone, Copy)]
pub struct Console {
    pub on_air: RwSignal<OnAirState>,
    pub on_air_key: RwSignal<Option<String>>,
    pub preview: RwSignal<Option<PreviewItem>>,
    pub tab: RwSignal<Tab>,
    /// Cuántas veces se volvió a tocar cada menú estando en él: lo devuelve a su inicio.
    homes: RwSignal<Vec<(Tab, u32)>>,
    pub themes: RwSignal<Vec<ThemeEntry>>,
    pub assignment: RwSignal<ThemeAssignment>,
    pub media: RwSignal<Vec<MediaItem>>,
    pub shortcuts: RwSignal<Vec<Shortcut>>,
    saved: Memo<HashSet<String>>,
    pub open_song: RwSignal<Option<i64>>,
    /// Sube al importar: Biblia y Canciones vuelven a pedir sus listas, sin tocar lo que está abierto.
    pub library_rev: RwSignal<u32>,
}

impl Console {
    fn new() -> Self {
        let themes = factory_themes().to_vec();
        let first = themes[0].id.clone();
        let shortcuts = RwSignal::new(Vec::<Shortcut>::new());
        Self {
            on_air: RwSignal::new(OnAirState::initial()),
            on_air_key: RwSignal::new(None),
            preview: RwSignal::new(None),
            tab: RwSignal::new(Tab::Bible),
            homes: RwSignal::new(Vec::new()),
            themes: RwSignal::new(themes),
            assignment: RwSignal::new(ThemeAssignment { song: first.clone(), bible: first }),
            media: RwSignal::new(Vec::new()),
            shortcuts,
            saved: Memo::new(move |_| shortcuts.with(|list| list.iter().map(|item| item.reference.clone()).collect())),
            open_song: RwSignal::new(None),
            library_rev: RwSignal::new(0),
        }
    }

    pub fn load_library(self) {
        spawn_local(async move {
            bridge::load(self.themes, "themes.list", json!([])).await;
            bridge::load(self.assignment, "themes.assignment", json!([])).await;
            bridge::load(self.media, "media.list", json!([])).await;
        });
    }

    pub fn load_shortcuts(self) {
        spawn_local(bridge::load(self.shortcuts, "shortcuts.list", json!([])));
    }

    pub fn open_tab(self, tab: Tab) {
        if self.tab.get_untracked() == tab {
            self.homes.update(|homes| match homes.iter_mut().find(|(id, _)| *id == tab) {
                Some((_, count)) => *count += 1,
                None => homes.push((tab, 1)),
            });
        }
        self.tab.set(tab);
    }

    /// Corre cada vez que se vuelve a tocar el menú de ese panel.
    pub fn on_home(self, tab: Tab, go_home: impl Fn() + 'static) {
        let count = Memo::new(move |_| {
            self.homes.with(|homes| homes.iter().find(|(id, _)| *id == tab).map_or(0, |(_, count)| *count))
        });
        Effect::new(move |_| {
            if count.get() > 0 {
                untrack(&go_home);
            }
        });
    }

    pub fn is_saved(self, reference: &str) -> bool {
        self.saved.with(|saved| saved.contains(reference))
    }

    // Quien lo guarda o lo saca es el programa, que avisa a todas las pantallas.
    pub fn toggle_shortcut(self, reference: &str) {
        let existing = self
            .shortcuts
            .with_untracked(|list| list.iter().find(|item| item.reference == reference).map(|item| item.id));
        match existing {
            Some(id) => bridge::send("shortcuts.remove", json!([id])),
            None => bridge::send("shortcuts.add", json!([reference])),
        }
    }

    pub async fn reorder_shortcuts(self, ids: Vec<i64>) {
        // Ya, sin esperar la respuesta: Ctrl y un número usan este orden.
        self.shortcuts.update(|list| list.sort_by_key(|item| ids.iter().position(|id| *id == item.id)));
        let _ = bridge::call::<Value>("shortcuts.reorder", json!([ids])).await;
        bridge::load(self.shortcuts, "shortcuts.list", json!([])).await;
    }

    pub fn show_preview(self, item: PreviewItem) {
        self.preview.set(Some(item));
    }

    pub fn send_to_air(self, item: PreviewItem) {
        self.on_air_key.set(item.key.clone());
        let slide = untrack(|| self.with_theme(&item));
        self.preview.set(Some(item));
        bridge::dispatch(&Action::ShowSlide { slide });
    }

    pub fn is_on_air(self, key: &str) -> bool {
        self.on_air_key.with(|current| current.as_deref() == Some(key))
    }

    // Cada diapositiva sale con el estilo de su tipo. Las fotos y videos no llevan estilo.
    pub fn with_theme(self, item: &PreviewItem) -> Slide {
        let mut slide = item.slide.clone();
        if item.kind != ItemKind::Media {
            let id = self.assignment.with(|assignment| {
                if item.kind == ItemKind::Bible { assignment.bible.clone() } else { assignment.song.clone() }
            });
            slide.theme = self.theme(&id);
        }
        slide
    }

    fn theme(self, id: &str) -> Option<ceflyrics_core::theme::Theme> {
        self.themes.with(|themes| themes.iter().find(|entry| entry.id == id).map(|entry| entry.theme.clone()))
    }

    // Una canción tiene varias diapositivas: el atajo la abre. Lo demás va a la vista previa.
    pub fn use_shortcut(self, shortcut: &Shortcut) {
        match shortcut_item(shortcut) {
            Some(item) => self.show_preview(item),
            None => {
                if self.tab.get_untracked() != Tab::Songs {
                    self.open_tab(Tab::Songs);
                }
                self.open_song.set(shortcut.song_id);
            }
        }
    }

    pub fn shortcut_to_air(self, shortcut: &Shortcut) {
        if let Some(item) = shortcut_item(shortcut) {
            self.send_to_air(item);
        }
    }

    /// Lo que muestra la barra al pasar por un atajo: de una canción, su primera diapositiva.
    pub fn shortcut_slide(self, shortcut: &Shortcut) -> Slide {
        match shortcut_item(shortcut) {
            Some(item) => self.with_theme(&item),
            None => Slide {
                body: shortcut.text.clone(),
                title: shortcut.title.clone(),
                theme: self.theme(&self.assignment.with(|assignment| assignment.song.clone())),
                media: None,
            },
        }
    }
}

pub fn shortcut_item(shortcut: &Shortcut) -> Option<PreviewItem> {
    match (shortcut.kind, &shortcut.media) {
        (ShortcutKind::Verse, _) => Some(PreviewItem {
            kind: ItemKind::Bible,
            key: Some(format!("bible:{}", shortcut.reference.rsplit(':').next()?)),
            slide: Slide { body: shortcut.text.clone(), title: shortcut.title.clone(), theme: None, media: None },
        }),
        (ShortcutKind::Media, Some(media)) => Some(PreviewItem {
            kind: ItemKind::Media,
            key: Some(format!("media:{}", media.id)),
            slide: media_slide(media, true),
        }),
        _ => None,
    }
}

/// El tipo que se lee en la barra y en la pestaña de atajos.
pub fn shortcut_type(shortcut: &Shortcut) -> &'static str {
    use ceflyrics_core::state::MediaKind;
    match (shortcut.kind, &shortcut.media) {
        (ShortcutKind::Song, _) => "song",
        (ShortcutKind::Verse, _) => "verse",
        (_, Some(media)) if media.kind == MediaKind::Video => "video",
        _ => "image",
    }
}

pub fn type_name(kind: &str) -> &'static str {
    match kind {
        "song" => "Canción",
        "verse" => "Versículo",
        "video" => "Video",
        _ => "Foto",
    }
}

pub const REMOVE_FAILED: &str = "No se pudo borrar. Probá de nuevo en un momento.";

pub const TYPE_FILTERS: [(&str, &str); 4] =
    [("song", "Canciones"), ("verse", "Versículos"), ("image", "Fotos"), ("video", "Videos")];
