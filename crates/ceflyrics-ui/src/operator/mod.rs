//! La consola del operador.

mod add_many;
mod auto_backup;
mod bible;
mod data_request;
mod film;
mod keys;
mod layout;
mod media;
mod shell;
mod shortcuts;
mod song_search;
mod songs;
mod styles;
mod timers;
mod title_bar;
mod transfer;
mod transmission;
mod update;

use std::collections::HashSet;

use ceflyrics_core::api::{AutoBackup, MediaItem, Shortcut, ShortcutKind, SongSearch, ThemeAssignment, media_slide};
use ceflyrics_core::state::{Action, MediaKind, OnAirState, Slide};
use ceflyrics_core::theme::{ThemeEntry, factory_themes};
use ceflyrics_core::timers::TimerConfig;
use ceflyrics_core::verse_parts::verse_parts;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

use crate::bridge;
use film::Frame;
use layout::Layout;
pub use shell::{App, is_live};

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

#[derive(Clone, PartialEq)]
pub enum SearchState {
    Idle,
    /// Cuántas carpetas lleva miradas.
    Running(u32),
    Done(SongSearch),
}

/// Lo que comparten los paneles.
#[derive(Clone, Copy)]
pub struct Console {
    pub on_air: RwSignal<OnAirState>,
    /// Lo último que se mandó desde acá. Deja de estar al aire si otra tecla o el celular mandan otra cosa.
    sent: RwSignal<Option<PreviewItem>>,
    on_air_key: Memo<Option<String>>,
    pub preview: RwSignal<Option<PreviewItem>>,
    pub tab: RwSignal<Tab>,
    /// Cuántas veces se volvió a tocar cada menú estando en él: lo devuelve a su inicio.
    homes: RwSignal<Vec<(Tab, u32)>>,
    pub themes: RwSignal<Vec<ThemeEntry>>,
    pub assignment: RwSignal<ThemeAssignment>,
    pub media: RwSignal<Vec<MediaItem>>,
    pub shortcuts: RwSignal<Vec<Shortcut>>,
    /// El tipo de atajo que se eligió ver en la barra de arriba.
    bar_type: RwSignal<Option<&'static str>>,
    saved: Memo<HashSet<String>>,
    pub timers: RwSignal<Vec<TimerConfig>>,
    pub open_song: RwSignal<Option<i64>>,
    /// La Biblia y el versículo de un atajo: el panel abre su capítulo, para seguir con los de al lado.
    open_verse: RwSignal<Option<(String, i64)>>,
    /// Sube al importar: Biblia y Canciones vuelven a pedir sus listas, sin tocar lo que está abierto.
    pub library_rev: RwSignal<u32>,
    /// Las canciones que se buscan en los discos. Sigue aunque se cambie de menú.
    pub song_search: RwSignal<SearchState>,
    /// La copia que se hace sola: dónde, cuándo fue la última y si falló.
    pub backup: RwSignal<Option<AutoBackup>>,
    /// Los tamaños de las partes y lo que está oculto.
    pub layout: RwSignal<Layout>,
    /// Las diapositivas que rodean a la elegida. `film_rev` sube cuando cambia una letra.
    pub film: RwSignal<Vec<Frame>>,
    pub film_rev: RwSignal<u32>,
}

impl Console {
    fn new() -> Self {
        let themes = factory_themes().to_vec();
        let first = themes[0].id.clone();
        let shortcuts = RwSignal::new(Vec::<Shortcut>::new());
        let on_air = RwSignal::new(OnAirState::initial());
        let sent = RwSignal::new(None::<PreviewItem>);
        Self {
            on_air,
            sent,
            on_air_key: Memo::new(move |_| {
                let item = sent.get()?;
                let is_shown = |slide: &Slide| slide.is_same(&item.slide);
                on_air.with(|state| state.slide.as_ref().is_some_and(is_shown)).then_some(item.key).flatten()
            }),
            preview: RwSignal::new(None),
            tab: RwSignal::new(Tab::Bible),
            homes: RwSignal::new(Vec::new()),
            themes: RwSignal::new(themes),
            assignment: RwSignal::new(ThemeAssignment { song: first.clone(), bible: first }),
            media: RwSignal::new(Vec::new()),
            shortcuts,
            bar_type: RwSignal::new(None),
            saved: Memo::new(move |_| shortcuts.with(|list| list.iter().map(|item| item.reference.clone()).collect())),
            timers: RwSignal::new(Vec::new()),
            open_song: RwSignal::new(None),
            open_verse: RwSignal::new(None),
            library_rev: RwSignal::new(0),
            song_search: RwSignal::new(SearchState::Idle),
            backup: RwSignal::new(None),
            layout: RwSignal::new(Layout::default()),
            film: RwSignal::new(Vec::new()),
            film_rev: RwSignal::new(0),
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

    pub fn load_timers(self) {
        spawn_local(bridge::load(self.timers, "timers.list", json!([])));
    }

    pub fn open_tab(self, tab: Tab) {
        if self.tab.get_untracked() == tab {
            self.homes.update(|homes| match homes.iter_mut().find(|(id, _)| *id == tab) {
                Some((_, count)) => *count += 1,
                None => homes.push((tab, 1)),
            });
        }
        self.show_tab(tab);
    }

    /// Lo muestra como estaba, aunque el panel esté oculto.
    pub fn show_tab(self, tab: Tab) {
        self.tab.set(tab);
        if !self.layout.with_untracked(|layout| layout.open) {
            self.layout.update(|layout| layout.open = true);
        }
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
            None => {
                // La barra muestra un tipo por vez: pasa al de este, para que se vea que quedó.
                self.bar_type.set(Some(self.reference_type(reference)));
                bridge::send("shortcuts.add", json!([reference]));
            }
        }
    }

    fn reference_type(self, reference: &str) -> &'static str {
        let is_video = |id: &str| {
            let is_it = |item: &MediaItem| item.id.to_string() == id && item.kind == MediaKind::Video;
            self.media.with_untracked(|media| media.iter().any(is_it))
        };
        match reference.split_once(':') {
            Some(("song", _)) => "song",
            Some(("verse", _)) => "verse",
            Some((_, id)) if is_video(id) => "video",
            _ => "image",
        }
    }

    /// Guarda en atajos, o saca, lo que está en la vista previa.
    pub fn toggle_previewed(self) {
        if let Some(reference) = self.preview.with_untracked(|item| reference_of(item.as_ref()?)) {
            self.toggle_shortcut(&reference);
        }
    }

    pub fn reorder_shortcuts(self, ids: Vec<i64>) {
        // Ya, sin esperar la respuesta: Ctrl y un número usan este orden.
        let mut list = self.shortcuts.get_untracked();
        list.sort_by_key(|item| ids.iter().position(|id| *id == item.id));
        bridge::set_now(self.shortcuts, list);
        bridge::send("shortcuts.reorder", json!([ids]));
    }

    pub fn show_preview(self, item: PreviewItem) {
        self.preview.set(Some(item));
    }

    pub fn send_to_air(self, item: PreviewItem) {
        self.sent.set(Some(item.clone()));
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

    pub fn theme(self, id: &str) -> Option<ceflyrics_core::theme::Theme> {
        self.themes.with(|themes| themes.iter().find(|entry| entry.id == id).map(|entry| entry.theme.clone()))
    }

    // Una canción tiene varias diapositivas: el atajo la abre. Lo demás va a la vista previa.
    pub fn use_shortcut(self, shortcut: &Shortcut) {
        match shortcut_item(shortcut) {
            Some(item) => {
                if let Some(verse) = shortcut_verse(shortcut) {
                    self.open_verse.set(Some(verse));
                }
                self.show_preview(item);
            }
            None => {
                self.show_tab(Tab::Songs);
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

/// Con qué nombre se guarda en atajos. Un texto suelto no se puede guardar.
pub fn reference_of(item: &PreviewItem) -> Option<String> {
    let (kind, id) = item.key.as_deref()?.split_once(':')?;
    match kind {
        "bible" => Some(format!("verse:{}:{id}", film::version_of(&item.slide)?)),
        // La clave de una canción lleva además la diapositiva.
        "song" => Some(format!("song:{}", id.split(':').next()?)),
        _ => Some(format!("{kind}:{id}")),
    }
}

/// "verse:RV1909:43003016": la Biblia y el versículo de un atajo.
pub fn shortcut_verse(shortcut: &Shortcut) -> Option<(String, i64)> {
    let (version, vid) = shortcut.reference.strip_prefix("verse:")?.split_once(':')?;
    Some((version.to_string(), vid.parse().ok()?))
}

/// De un versículo largo, la primera parte: las otras siguen con las flechas.
pub fn shortcut_text(shortcut: &Shortcut) -> String {
    verse_parts(&shortcut.text).into_iter().next().unwrap_or_default()
}

pub fn shortcut_item(shortcut: &Shortcut) -> Option<PreviewItem> {
    match (shortcut.kind, &shortcut.media) {
        (ShortcutKind::Verse, _) => Some(PreviewItem {
            kind: ItemKind::Bible,
            key: Some(format!("bible:{}", shortcut.reference.rsplit(':').next()?)),
            slide: Slide { body: shortcut_text(shortcut), title: shortcut.title.clone(), theme: None, media: None },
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
