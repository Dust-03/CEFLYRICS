use ceflyrics_core::api::{
    BibleBook, BibleInfo, BibleSearchResult, BibleVerse, MediaItem, Shortcut, ShortcutKind, Song, SongSummary,
    ThemeAssignment,
};
use ceflyrics_core::bible_groups::{TESTAMENTS, book_group, book_short_name};
use ceflyrics_core::keys::{KeyAction, KeyButton, default_key_buttons, key_action_to_action};
use ceflyrics_core::lan::MAX_SONG_RESULTS;
use ceflyrics_core::state::{Action, OnAirState, OutputMode, Slide};
use ceflyrics_core::theme::ThemeEntry;
use ceflyrics_core::timers::TimerConfig;
use ceflyrics_core::verse_parts::verse_parts;
use gloo_timers::callback::Timeout;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use web_sys::{Element, PointerEvent, TouchEvent};

use super::connection::{self, Connection, Event};
use super::data::{Data, UploadNote, upload_files};
use super::timers::{TimerForm, Timers};
use crate::common::{Screen, media_slide};
use crate::operator::{is_live, mode_of};
use crate::reorder::move_to;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-remoto", $($t)* } }; }

const DOUBLE_TAP_MS: f64 = 350.0;
const HOLD_MS: u32 = 350;
const MOVE_LIMIT: i32 = 10;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Bible,
    Song,
    Media,
}

#[derive(Clone, PartialEq)]
struct Item {
    kind: Kind,
    key: String,
    label: String,
    slide: Slide,
    part: usize,
}

impl Item {
    /// El versículo, si es uno.
    fn vid(&self) -> Option<i64> {
        (self.kind == Kind::Bible).then(|| self.key.rsplit(':').next()?.parse().ok()).flatten()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Bible,
    Songs,
    Media,
    Shortcuts,
    Timers,
    Data,
}

const TABS: [(Tab, &str, &str); 5] = [
    (Tab::Bible, "biblia", "Biblia"),
    (Tab::Songs, "canciones", "Canciones"),
    (Tab::Media, "medios", "Medios"),
    (Tab::Shortcuts, "atajos", "Atajos"),
    (Tab::Timers, "tiempo", "Tiempo"),
];

/// Todo lo que se ve en el celular.
#[derive(Clone, Copy)]
pub struct Phone {
    pub connection: Connection,
    pub on_air: RwSignal<OnAirState>,
    online: RwSignal<bool>,
    /// Los mismos botones de salida que la consola, con los nombres que les pusieron ahí.
    key_buttons: RwSignal<Vec<KeyButton>>,
    tab: RwSignal<Tab>,
    selected: RwSignal<Option<Item>>,
    air_key: RwSignal<Option<String>>,
    last_tap: StoredValue<(String, f64)>,

    bibles: RwSignal<Vec<BibleInfo>>,
    version: RwSignal<String>,
    books: RwSignal<Vec<BibleBook>>,
    query: RwSignal<String>,
    book: RwSignal<Option<BibleBook>>,
    chapter: RwSignal<Option<i64>>,
    chapter_ids: RwSignal<Vec<i64>>,
    current_id: RwSignal<Option<i64>>,
    current_part: RwSignal<usize>,
    verses: RwSignal<Vec<BibleVerse>>,

    song_query: RwSignal<String>,
    songs: RwSignal<Vec<SongSummary>>,
    song: RwSignal<Option<Song>>,
    slide_index: RwSignal<Option<usize>>,

    media: RwSignal<Vec<MediaItem>>,
    shortcuts: RwSignal<Vec<Shortcut>>,
    pub timers: RwSignal<Vec<TimerConfig>>,
    pub timer_form: RwSignal<Option<TimerForm>>,
    themes: RwSignal<Vec<ThemeEntry>>,
    assignment: RwSignal<Option<ThemeAssignment>>,

    pub upload_note: RwSignal<String>,
    pub data_note: RwSignal<Option<(&'static str, String)>>,
    pub data_busy: RwSignal<bool>,
}

impl Phone {
    fn new(token: String, on_rejected: impl Fn(Connection) + 'static) -> Self {
        // La conexión avisa por acá, y puede hacerlo recién cuando todo esto ya existe.
        let slot = StoredValue::new_local(None::<Phone>);
        let connection = Connection::new(token, move |event| {
            let Some(phone) = slot.try_get_value().flatten() else { return };
            match event {
                Event::State(state) => phone.on_air.set(*state),
                Event::Online(online) => {
                    let was_offline = !phone.online.get_untracked();
                    phone.online.set(online);
                    if online && was_offline {
                        spawn_local(phone.load());
                    }
                }
                Event::Shortcuts => spawn_local(phone.load_shortcuts()),
                Event::Timers => spawn_local(phone.load_timers()),
                Event::Media => spawn_local(phone.load_media()),
                Event::Themes => spawn_local(phone.load_themes()),
                Event::Songs => spawn_local(phone.refresh_songs()),
                Event::Keys => spawn_local(phone.load_keys()),
                Event::Rejected => {
                    // Esto cierra la conexión: se espera a salir de su propio aviso.
                    on_rejected(phone.connection);
                }
            }
        });
        let phone = Self {
            connection,
            on_air: RwSignal::new(OnAirState::initial()),
            online: RwSignal::new(false),
            key_buttons: RwSignal::new(default_key_buttons()),
            tab: RwSignal::new(Tab::Bible),
            selected: RwSignal::new(None),
            air_key: RwSignal::new(None),
            last_tap: StoredValue::new((String::new(), 0.0)),
            bibles: RwSignal::new(Vec::new()),
            version: RwSignal::new(String::new()),
            books: RwSignal::new(Vec::new()),
            query: RwSignal::new(String::new()),
            book: RwSignal::new(None),
            chapter: RwSignal::new(None),
            chapter_ids: RwSignal::new(Vec::new()),
            current_id: RwSignal::new(None),
            current_part: RwSignal::new(0),
            verses: RwSignal::new(Vec::new()),
            song_query: RwSignal::new(String::new()),
            songs: RwSignal::new(Vec::new()),
            song: RwSignal::new(None),
            slide_index: RwSignal::new(None),
            media: RwSignal::new(Vec::new()),
            shortcuts: RwSignal::new(Vec::new()),
            timers: RwSignal::new(Vec::new()),
            timer_form: RwSignal::new(None),
            themes: RwSignal::new(Vec::new()),
            assignment: RwSignal::new(None),
            upload_note: RwSignal::new(String::new()),
            data_note: RwSignal::new(None),
            data_busy: RwSignal::new(false),
        };
        slot.set_value(Some(phone));
        phone
    }

    async fn fill<T: DeserializeOwned + Send + Sync + 'static>(self, signal: RwSignal<T>, method: &str, args: Value) {
        if let Some(value) = self.connection.call(method, args).await {
            signal.set(value);
        }
    }

    async fn load(self) {
        self.fill(self.bibles, "bible.list", json!([])).await;
        if self.version.with_untracked(String::is_empty) {
            let first = self.bibles.with_untracked(|list| list.first().map(|bible| bible.code.clone()));
            self.version.set(first.unwrap_or_default());
        }
        // Lo que se escribió mientras cargaba necesitaba la versión para buscar.
        if self.query.with_untracked(|query| !query.trim().is_empty()) {
            spawn_local(self.search_bible());
        }
        self.load_themes().await;
        self.load_media().await;
        self.load_shortcuts().await;
        self.search_songs().await;
        self.load_keys().await;
        self.load_timers().await;
        self.load_books().await;
    }

    pub async fn load_lists(self) {
        self.load_media().await;
        self.load_themes().await;
        self.load_shortcuts().await;
        self.load_timers().await;
    }

    async fn load_shortcuts(self) {
        self.fill(self.shortcuts, "shortcuts.list", json!([])).await;
    }

    pub async fn load_media(self) {
        self.fill(self.media, "media.list", json!([])).await;
    }

    pub async fn load_timers(self) {
        self.fill(self.timers, "timers.list", json!([])).await;
    }

    async fn load_themes(self) {
        self.fill(self.themes, "themes.list", json!([])).await;
        self.fill(self.assignment, "themes.assignment", json!([])).await;
    }

    async fn load_keys(self) {
        self.fill(self.key_buttons, "keys.list", json!([])).await;
    }

    async fn load_books(self) {
        self.fill(self.books, "bible.books", json!([self.version.get_untracked()])).await;
    }

    fn toggle_star(self, reference: String) {
        let id = self
            .shortcuts
            .with_untracked(|list| list.iter().find(|item| item.reference == reference).map(|item| item.id));
        spawn_local(async move {
            let _ = match id {
                Some(id) => self.connection.call::<Value>("shortcuts.remove", json!([id])).await,
                None => self.connection.call::<Value>("shortcuts.add", json!([reference])).await,
            };
            self.load_shortcuts().await;
        });
    }

    fn with_theme(self, item: &Item) -> Slide {
        let mut slide = item.slide.clone();
        if item.kind != Kind::Media {
            let id = self.assignment.with_untracked(|assignment| {
                let assignment = assignment.as_ref()?;
                Some(if item.kind == Kind::Bible { assignment.bible.clone() } else { assignment.song.clone() })
            });
            slide.theme = self.themes.with_untracked(|themes| {
                themes.iter().find(|entry| Some(&entry.id) == id.as_ref()).map(|entry| entry.theme.clone())
            });
        }
        slide
    }

    fn choose(self, item: Item) {
        if let Some(vid) = item.vid() {
            self.current_id.set(Some(vid));
            self.current_part.set(item.part);
        }
        self.selected.set(Some(item));
    }

    // Un toque elige; dos seguidos lo mandan al aire.
    fn tap(self, item: Item) {
        let moment = js_sys::Date::now();
        let twice = self.last_tap.with_value(|(key, at)| *key == item.key && moment - at < DOUBLE_TAP_MS);
        self.last_tap.set_value((item.key.clone(), if twice { 0.0 } else { moment }));
        if twice {
            self.send_to_air(item);
        } else {
            self.choose(item);
        }
    }

    fn send_to_air(self, item: Item) {
        self.air_key.set(Some(item.key.clone()));
        self.connection.dispatch(&Action::ShowSlide { slide: self.with_theme(&item) });
        self.choose(item);
    }

    fn verse_item(self, verse: &BibleVerse, part: usize) -> Item {
        let version = self.version.get_untracked();
        Item {
            kind: Kind::Bible,
            key: format!("bible:{version}:{}", verse.vid),
            label: verse.label.clone(),
            slide: Slide {
                body: verse_parts(&verse.text).into_iter().nth(part).unwrap_or_else(|| verse.text.clone()),
                title: format!("{} · {version}", verse.label),
                theme: None,
                media: None,
            },
            part,
        }
    }

    fn clear_verses(self) {
        self.verses.set(Vec::new());
        self.chapter_ids.set(Vec::new());
        self.current_id.set(None);
        self.current_part.set(0);
    }

    fn clear_bible(self) {
        self.query.set(String::new());
        self.book.set(None);
        self.chapter.set(None);
        self.clear_verses();
    }

    async fn search_bible(self) {
        let text = self.query.with_untracked(|query| query.trim().to_string());
        self.book.set(None);
        self.chapter.set(None);
        if text.is_empty() {
            self.clear_verses();
            return;
        }
        let is_old = || self.query.with_untracked(|query| query.trim() != text);
        let version = self.version.get_untracked();
        let Some(result) = self.connection.call("bible.search", json!([version, text])).await else { return };
        if is_old() {
            return;
        }
        let (verses, ids, current) = match result {
            BibleSearchResult::Reference { book, chapter, verses } => {
                let args = json!([version, book, chapter]);
                let ids: Vec<i64> = self.connection.call("bible.chapter-verse-ids", args).await.unwrap_or_default();
                let first = verses.first().map(|verse| verse.vid);
                (verses, ids, first)
            }
            BibleSearchResult::Text { verses, .. } => (verses, Vec::new(), None),
        };
        if is_old() {
            return;
        }
        self.verses.set(verses);
        self.chapter_ids.set(ids);
        self.current_id.set(current);
        self.current_part.set(0);
    }

    async fn open_chapter(self, number: i64) {
        let Some(book) = self.book.with_untracked(|book| book.as_ref().map(|book| book.book)) else { return };
        self.chapter.set(Some(number));
        let args = json!([self.version.get_untracked(), book, number]);
        let verses: Vec<BibleVerse> = self.connection.call("bible.chapter", args).await.unwrap_or_default();
        self.chapter_ids.set(verses.iter().map(|verse| verse.vid).collect());
        self.verses.set(verses);
        self.current_id.set(None);
        self.current_part.set(0);
    }

    async fn change_version(self) {
        self.load_books().await;
        match self.chapter.get_untracked() {
            Some(chapter) if self.book.with_untracked(Option::is_some) => self.open_chapter(chapter).await,
            _ => self.search_bible().await,
        }
    }

    fn navigation_ids(self) -> Vec<i64> {
        let ids = self.chapter_ids.get();
        if ids.is_empty() { self.verses.with(|verses| verses.iter().map(|verse| verse.vid).collect()) } else { ids }
    }

    async fn fetch_verse(self, vid: i64) -> Option<BibleVerse> {
        let visible = self.verses.with_untracked(|verses| verses.iter().find(|verse| verse.vid == vid).cloned());
        if visible.is_some() {
            return visible;
        }
        self.connection.call::<Option<BibleVerse>>("bible.verse", json!([self.version.get_untracked(), vid])).await?
    }

    // De versículo en versículo, y dentro de uno largo, de parte en parte. Todo sale al aire.
    async fn move_verse(self, forward: bool) {
        let ids = untrack(|| self.navigation_ids());
        let from = self
            .current_id
            .get_untracked()
            .or_else(|| self.selected.with_untracked(|item| item.as_ref().and_then(Item::vid)));
        if let Some(verse) = match from {
            Some(vid) => self.fetch_verse(vid).await,
            None => None,
        } {
            let part = self.current_part.get_untracked();
            if forward && part + 1 < verse_parts(&verse.text).len() {
                self.send_to_air(self.verse_item(&verse, part + 1));
                return;
            }
            if !forward && part > 0 {
                self.send_to_air(self.verse_item(&verse, part - 1));
                return;
            }
        }
        let index = from.and_then(|vid| ids.iter().position(|id| *id == vid));
        let next = match (index, forward) {
            (Some(index), true) => ids.get(index + 1),
            (Some(index), false) => index.checked_sub(1).and_then(|index| ids.get(index)),
            (None, true) => ids.first(),
            (None, false) => None,
        };
        let Some(vid) = next.copied() else { return };
        let Some(verse) = self.fetch_verse(vid).await else { return };
        if !self.verses.with_untracked(|verses| verses.iter().any(|item| item.vid == vid)) {
            self.verses.set(vec![verse.clone()]);
        }
        let part = if forward { 0 } else { verse_parts(&verse.text).len().saturating_sub(1) };
        self.send_to_air(self.verse_item(&verse, part));
    }

    async fn search_songs(self) {
        self.fill(self.songs, "songs.list", json!([self.song_query.get_untracked()])).await;
    }

    // La canción abierta se actualiza sin perder la diapositiva elegida; si la borraron, se cierra.
    async fn refresh_songs(self) {
        self.search_songs().await;
        let open = || self.song.with_untracked(|song| song.as_ref().map(|song| song.id));
        let Some(id) = open() else { return };
        let fresh = self.connection.call::<Option<Song>>("songs.get", json!([id])).await;
        if let Some(fresh) = fresh.filter(|_| open() == Some(id)) {
            self.song.set(fresh);
        }
    }

    async fn open_song(self, id: i64) {
        self.song.set(self.connection.call::<Option<Song>>("songs.get", json!([id])).await.flatten());
        self.slide_index.set(None);
    }

    fn show_song_slide(self, index: usize) {
        let item = self.song.with_untracked(|song| {
            let song = song.as_ref()?;
            Some(Item {
                kind: Kind::Song,
                key: format!("song:{}:{index}", song.id),
                label: song.title.clone(),
                slide: Slide {
                    body: song.slides.get(index)?.text.clone(),
                    title: String::new(),
                    theme: None,
                    media: None,
                },
                part: 0,
            })
        });
        if let Some(item) = item {
            self.slide_index.set(Some(index));
            self.send_to_air(item);
        }
    }

    fn use_shortcut(self, shortcut: &Shortcut) {
        match (shortcut.kind, &shortcut.media, shortcut.song_id) {
            (ShortcutKind::Media, Some(media), _) => self.tap(media_item(media)),
            (ShortcutKind::Verse, ..) => {
                // "verse:RV1909:43003016": acá la clave lleva también la versión.
                let place = shortcut.reference.split_once(':').map_or("", |(_, place)| place);
                self.tap(Item {
                    kind: Kind::Bible,
                    key: format!("bible:{place}"),
                    label: shortcut.title.clone(),
                    slide: Slide {
                        body: shortcut.text.clone(),
                        title: shortcut.title.clone(),
                        theme: None,
                        media: None,
                    },
                    part: 0,
                });
            }
            (_, _, Some(id)) => {
                self.tab.set(Tab::Songs);
                spawn_local(self.open_song(id));
            }
            _ => {}
        }
    }

    // Volver a tocar la pestaña en la que se está lleva al inicio de ese menú.
    fn open_tab(self, tab: Tab, content: NodeRef<html::Main>) {
        if self.tab.get_untracked() == tab {
            match tab {
                Tab::Bible => self.clear_bible(),
                Tab::Songs => {
                    self.song.set(None);
                    self.song_query.set(String::new());
                    spawn_local(self.search_songs());
                }
                Tab::Timers => self.timer_form.set(None),
                _ => {}
            }
            if let Some(content) = content.get_untracked() {
                content.set_scroll_top(0);
            }
        }
        self.tab.set(tab);
    }

    fn is_selected(self, key: &str) -> bool {
        self.selected.with(|item| item.as_ref().is_some_and(|item| item.key == key))
    }
}

fn media_item(item: &MediaItem) -> Item {
    Item {
        kind: Kind::Media,
        key: format!("media:{}", item.id),
        label: item.name.clone(),
        slide: media_slide(item, true),
        part: 0,
    }
}

#[component]
pub fn Remote(token: String, on_leave: impl Fn(Connection, bool) + Copy + Send + 'static) -> impl IntoView {
    let phone = Phone::new(token, move |connection| {
        Timeout::new(0, move || on_leave(connection, true)).forget();
    });
    provide_context(phone);
    let content = NodeRef::<html::Main>::new();
    let live = Memo::new(move |_| phone.on_air.with(is_live));

    let buttons = move || {
        phone
            .key_buttons
            .get()
            .into_iter()
            .map(|KeyButton { label, action, .. }| {
                let mode = mode_of(action);
                let active = move || mode.is_some_and(|mode| phone.on_air.with(|state| state.mode == mode));
                let name = match action {
                    KeyAction::Wallpaper => Some("wallpaper"),
                    KeyAction::Background => Some("background"),
                    KeyAction::Black => Some("black"),
                    KeyAction::Clear => None,
                };
                v! {
                    <button
                        id=mode.is_none().then_some("control-quitar")
                        data-modo=name
                        class:primary=active
                        on:click=move |_| phone.connection.dispatch(&key_action_to_action(action))
                    >
                        {label}
                    </button>
                }
            })
            .collect_view()
    };
    let panel = move || match phone.tab.get() {
        Tab::Bible => view! { <Bible /> }.into_any(),
        Tab::Songs => view! { <Songs /> }.into_any(),
        Tab::Media => view! { <Media /> }.into_any(),
        Tab::Shortcuts => view! { <Shortcuts /> }.into_any(),
        Tab::Timers => view! { <Timers /> }.into_any(),
        Tab::Data => view! { <Data /> }.into_any(),
    };

    v! {
        <div class="remote">
            <header>
                <div class="screen-row">
                    <div class="preview" class:lit=live>
                        <Screen id="control-aire" state=phone.on_air now=connection::now />
                    </div>
                    <div class="modes">{buttons}</div>
                </div>
                {move || (!phone.online.get()).then(|| v! { <p id="control-offline" class="offline">"Buscando la PC…"</p> })}
            </header>
            <main node_ref=content>{panel}</main>
            <Footer content=content on_leave=move || on_leave(phone.connection, false) />
        </div>
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Bottom {
    Leaving,
    Song,
    Verse,
    Send,
}

#[component]
fn Footer(content: NodeRef<html::Main>, on_leave: impl Fn() + Copy + Send + 'static) -> impl IntoView {
    let phone = expect_context::<Phone>();
    let leaving = RwSignal::new(false);
    // Lo elegido con un toque que todavía no está al aire: mientras tanto se ve "Al aire" y no las flechas.
    let can_send = Memo::new(move |_| {
        let on_air = phone.on_air.with(|state| state.slide.is_some() && state.mode == OutputMode::Live);
        phone.selected.with(|item| {
            item.as_ref().is_some_and(|item| !(on_air && phone.air_key.with(|key| key.as_ref() == Some(&item.key))))
        })
    });
    let bottom = Memo::new(move |_| {
        if leaving.get() {
            Bottom::Leaving
        } else if phone.tab.get() == Tab::Songs && phone.song.with(Option::is_some) {
            Bottom::Song
        } else if phone.tab.get() == Tab::Bible && !can_send.get() && !phone.navigation_ids().is_empty() {
            Bottom::Verse
        } else {
            Bottom::Send
        }
    });
    let place = Memo::new(move |_| {
        let ids = phone.navigation_ids();
        let current = phone.current_id.get();
        let index = current.and_then(|vid| ids.iter().position(|id| *id == vid));
        let parts = phone.verses.with(|verses| {
            verses.iter().find(|verse| Some(verse.vid) == current).map_or(0, |verse| verse_parts(&verse.text).len())
        });
        let part = phone.current_part.get();
        let back = part > 0 || index.is_some_and(|index| index > 0);
        let on = part + 1 < parts || index.map_or(!ids.is_empty(), |index| index + 1 < ids.len());
        (back, on)
    });
    let at_end = move || {
        let count = phone.song.with(|song| song.as_ref().map_or(0, |song| song.slides.len()));
        phone.slide_index.get().map_or(0, |index| index + 1) >= count
    };

    let action = move || {
        match bottom.get() {
        Bottom::Leaving => v! {
            <p id="control-confirmar" class="confirm">"¿Desvincular este celular? Después hay que escribir el PIN de nuevo."</p>
            <div class="stepper">
                <button id="control-salir-no" on:click=move |_| leaving.set(false)>"Cancelar"</button>
                <button id="control-salir-si" class="live" on:click=move |_| on_leave()>"Sí, desvincular"</button>
            </div>
        }
        .into_any(),
        Bottom::Song => v! {
            <div class="stepper">
                <button
                    id="control-anterior"
                    disabled=move || phone.slide_index.get().unwrap_or(0) == 0
                    on:click=move |_| {
                        if let Some(index) = phone.slide_index.get_untracked().and_then(|index| index.checked_sub(1)) {
                            phone.show_song_slide(index);
                        }
                    }
                >
                    "‹ Anterior"
                </button>
                <button
                    id="control-siguiente"
                    class="live"
                    disabled=at_end
                    on:click=move |_| phone.show_song_slide(phone.slide_index.get_untracked().map_or(0, |index| index + 1))
                >
                    "Siguiente ›"
                </button>
            </div>
        }
        .into_any(),
        Bottom::Verse => v! {
            <div class="stepper">
                <button
                    id="control-versiculo-anterior"
                    disabled=move || !place.get().0
                    on:click=move |_| spawn_local(phone.move_verse(false))
                >
                    "‹ Anterior"
                </button>
                <button
                    id="control-versiculo-siguiente"
                    class="live"
                    disabled=move || !place.get().1
                    on:click=move |_| spawn_local(phone.move_verse(true))
                >
                    "Siguiente ›"
                </button>
            </div>
        }
        .into_any(),
        Bottom::Send => v! {
            <button
                id="control-aire-boton"
                class="live send"
                disabled=move || !can_send.get()
                on:click=move |_| {
                    if let Some(item) = phone.selected.get_untracked() {
                        phone.send_to_air(item);
                    }
                }
            >
                {move || match phone.selected.get() {
                    Some(item) => format!("Al aire: {}", item.label),
                    None => "Un toque elige, dos van al aire".into(),
                }}
            </button>
        }
        .into_any(),
    }
    };
    let tabs = TABS
        .iter()
        .map(|&(tab, id, label)| {
            v! {
                <button
                    id=format!("control-tab-{id}")
                    class:active=move || phone.tab.get() == tab
                    on:click=move |_| phone.open_tab(tab, content)
                >
                    {label}
                </button>
            }
        })
        .collect_view();

    v! {
        <footer>
            {action}
            <nav>
                {tabs}
                <button
                    id="control-tab-datos"
                    class:active=move || phone.tab.get() == Tab::Data
                    aria-label="Exportar o importar todo"
                    on:click=move |_| phone.open_tab(Tab::Data, content)
                >
                    <svg
                        viewBox="0 0 24 24"
                        width="20"
                        height="20"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="2"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                        aria-hidden="true"
                    >
                        <path d="M7 20V5M3 9l4-4 4 4M17 4v15M13 15l4 4 4-4" />
                    </svg>
                </button>
                <button
                    id="control-salir"
                    class="leave"
                    aria-label="Desvincular este celular"
                    on:click=move |_| leaving.set(true)
                >
                    <svg
                        viewBox="0 0 24 24"
                        width="20"
                        height="20"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="2"
                        stroke-linecap="round"
                        aria-hidden="true"
                    >
                        <path d="M12 3v9M6.8 6.8a7.5 7.5 0 1 0 10.4 0" />
                    </svg>
                </button>
            </nav>
        </footer>
    }
}

#[component]
fn Star(reference: String) -> impl IntoView {
    let phone = expect_context::<Phone>();
    let saved_reference = reference.clone();
    let saved =
        Memo::new(move |_| phone.shortcuts.with(|list| list.iter().any(|item| item.reference == saved_reference)));
    let target = reference.clone();
    v! {
        <button
            class="star"
            class:saved=saved
            data-estrella=reference
            aria-label=move || if saved.get() { "Quitar de atajos" } else { "Guardar en atajos" }
            on:click=move |_| phone.toggle_star(target.clone())
        >
            <svg
                viewBox="0 0 24 24"
                width="22"
                height="22"
                stroke="currentColor"
                stroke-width="1.8"
                stroke-linejoin="round"
                aria-hidden="true"
            >
                <path d="m12 4 2.4 5 5.6.8-4 3.9.9 5.5-4.9-2.6-4.9 2.6.9-5.5-4-3.9 5.6-.8L12 4Z" />
            </svg>
        </button>
    }
}

#[component]
fn Bible() -> impl IntoView {
    let phone = expect_context::<Phone>();
    let Phone { query, book, chapter, books, verses, version, bibles, .. } = phone;
    let searching = Memo::new(move |_| query.with(|query| !query.trim().is_empty()));
    let options = move || {
        bibles
            .get()
            .into_iter()
            .map(|bible| {
                let code = bible.code.clone();
                v! { <option value=bible.code.clone() prop:selected=move || version.get() == code>{bible.code.clone()}</option> }
            })
            .collect_view()
    };
    let shelves = move || {
        let books = books.get();
        TESTAMENTS
            .iter()
            .filter_map(|testament| {
                let range = i64::from(testament.from)..=i64::from(testament.to);
                let list: Vec<_> = books.iter().filter(|entry| range.contains(&entry.book)).cloned().collect();
                (!list.is_empty()).then(|| {
                    let list = list
                        .into_iter()
                        .map(|entry| {
                            let number = entry.book as u8;
                            v! {
                                <button
                                    class="book"
                                    style=format!("--group: var(--g-{})", book_group(number).id)
                                    on:click=move |_| book.set(Some(entry.clone()))
                                >
                                    {book_short_name(number)}
                                </button>
                            }
                        })
                        .collect_view();
                    v! {
                        <section>
                            <h3>{testament.name}</h3>
                            <div class="grid books">{list}</div>
                        </section>
                    }
                })
            })
            .collect_view()
    };
    let list = move || {
        verses
            .get()
            .into_iter()
            .map(|verse| {
                let item = phone.verse_item(&verse, 0);
                let key = item.key.clone();
                let reference = format!("verse:{}:{}", version.get_untracked(), verse.vid);
                v! {
                    <li class="starred">
                        <button
                            class="row"
                            class:on=move || phone.is_selected(&key)
                            on:click=move |_| phone.tap(item.clone())
                        >
                            <small>{verse.label}</small>
                            " "
                            {verse.text}
                        </button>
                        <Star reference=reference />
                    </li>
                }
            })
            .collect_view()
    };
    let body = move || match (book.get(), chapter.get()) {
        (Some(current), None) => {
            let numbers = (1..=current.chapters)
                .map(
                    |number| v! { <button on:click=move |_| spawn_local(phone.open_chapter(number))>{number}</button> },
                )
                .collect_view();
            v! {
                <h2>{current.name}</h2>
                <div class="grid numbers">{numbers}</div>
            }
            .into_any()
        }
        (None, _) if !searching.get() => shelves.into_any(),
        (current, chapter) => v! {
            {current.map(|book| v! { <h2>{format!("{} {}", book.name, chapter.unwrap_or(1))}</h2> })}
            <ul>{list}</ul>
        }
        .into_any(),
    };
    v! {
        <div class="search">
            <input
                id="control-buscar"
                type="search"
                placeholder="Cita o palabra"
                prop:value=query
                on:input:target=move |event| {
                    query.set(event.target().value());
                    spawn_local(phone.search_bible());
                }
            />
            <select
                aria-label="Versión"
                on:change:target=move |event| {
                    version.set(event.target().value());
                    spawn_local(phone.change_version());
                }
            >
                {options}
            </select>
        </div>
        {move || (searching.get() || book.with(Option::is_some)).then(|| v! {
            <button class="back" on:click=move |_| phone.clear_bible()>"‹ Libros"</button>
        })}
        {body}
    }
}

#[component]
fn Songs() -> impl IntoView {
    let phone = expect_context::<Phone>();
    let Phone { song, songs, song_query, slide_index, .. } = phone;
    move || match song.get() {
        Some(open) => {
            let slides = open
                .slides
                .into_iter()
                .enumerate()
                .map(|(index, slide)| {
                    v! {
                        <li>
                            <button
                                class="row"
                                class:on=move || slide_index.get() == Some(index)
                                on:click=move |_| phone.show_song_slide(index)
                            >
                                <small>{slide.label}</small>
                                " "
                                <span class="lyrics">{slide.text}</span>
                            </button>
                        </li>
                    }
                })
                .collect_view();
            v! {
                <button class="back" on:click=move |_| song.set(None)>"‹ Canciones"</button>
                <div class="starred heading">
                    <h2>{open.title}</h2>
                    <Star reference=format!("song:{}", open.id) />
                </div>
                <ul id="control-diapositivas">{slides}</ul>
            }
            .into_any()
        }
        None => {
            let list = move || {
                let list = songs.get();
                if list.is_empty() {
                    return v! { <p class="empty">"No hay canciones."</p> }.into_any();
                }
                let more = (list.len() >= MAX_SONG_RESULTS).then(|| {
                    v! {
                        <p class="hint">
                            {format!("La lista muestra hasta {MAX_SONG_RESULTS} canciones. Si no ves la que buscás, escribí más del título o de la letra.")}
                        </p>
                    }
                });
                let rows = list
                    .into_iter()
                    .map(|item| {
                        let id = item.id;
                        v! {
                            <li>
                                <button class="row" on:click=move |_| spawn_local(phone.open_song(id))>
                                    {item.title}
                                    " "
                                    <small>{item.author}</small>
                                </button>
                            </li>
                        }
                    })
                    .collect_view();
                v! { <ul>{rows}</ul> {more} }.into_any()
            };
            v! {
                <input
                    type="search"
                    placeholder="Buscar canción"
                    prop:value=song_query
                    on:input:target=move |event| {
                        song_query.set(event.target().value());
                        spawn_local(phone.search_songs());
                    }
                />
                {list}
            }
            .into_any()
        }
    }
}

#[component]
fn Media() -> impl IntoView {
    let phone = expect_context::<Phone>();
    let grid = move || {
        let list = phone.media.get();
        if list.is_empty() {
            return v! { <p class="empty">"No hay fotos ni videos."</p> }.into_any();
        }
        let photos = list
            .into_iter()
            .map(|file| {
                let item = media_item(&file);
                let key = item.key.clone();
                let reference = item.key.clone();
                let picture = match file.thumb {
                    Some(thumb) => v! { <img src=thumb alt=file.name loading="lazy" /> }.into_any(),
                    None => file.name.into_any(),
                };
                v! {
                    <div class="starred">
                        <button
                            class="photo"
                            class:on=move || phone.is_selected(&key)
                            on:click=move |_| phone.tap(item.clone())
                        >
                            {picture}
                        </button>
                        <Star reference=reference />
                    </div>
                }
            })
            .collect_view();
        v! { <div class="grid photos">{photos}</div> }.into_any()
    };
    v! {
        <label class="upload">
            "+ Subir fotos o videos "
            <input
                id="control-subir"
                type="file"
                accept="image/*,video/*"
                multiple
                on:change:target=move |event| upload_files(phone, &event.target())
                hidden
            />
        </label>
        <UploadNote />
        {grid}
    }
}

fn closest(event: &web_sys::Event, selector: &str) -> Option<Element> {
    event.target()?.dyn_into::<Element>().ok()?.closest(selector).ok()?
}

// Mantener apretado y arrastrar, como en la PC. Se cancela si el dedo se mueve antes de tiempo:
// ahí lo que quiere hacer es desplazar la lista.
#[component]
fn Shortcuts() -> impl IntoView {
    let phone = expect_context::<Phone>();
    let shortcuts = phone.shortcuts;
    let dragged = RwSignal::new(None::<i64>);
    let just_dragged = StoredValue::new(false);
    let start_y = StoredValue::new(0);
    let hold = StoredValue::new_local(None::<Timeout>);
    let list = NodeRef::<html::Ul>::new();

    let move_dragged = move |y: i32| {
        let (Some(list), Some(id)) = (list.get_untracked(), dragged.get_untracked()) else { return };
        let rows = list.children();
        let target = (0..rows.length()).filter_map(|index| rows.item(index)).find(|row| {
            let area = row.get_bounding_client_rect();
            (area.top()..=area.bottom()).contains(&f64::from(y))
        });
        let target = target.and_then(|row| row.get_attribute("data-id")?.parse::<i64>().ok());
        if let Some(target) = target.filter(|target| *target != id) {
            shortcuts.update(|list| move_to(list, id, target));
        }
    };
    let finish = move || {
        hold.set_value(None);
        if dragged.get_untracked().is_none() {
            return;
        }
        dragged.set(None);
        just_dragged.set_value(true);
        Timeout::new(300, move || {
            let _ = just_dragged.try_set_value(false);
        })
        .forget();
        let ids: Vec<i64> = shortcuts.with_untracked(|list| list.iter().map(|item| item.id).collect());
        spawn_local(async move { drop(phone.connection.call::<Value>("shortcuts.reorder", json!([ids])).await) });
    };
    let press = move |event: PointerEvent| {
        if closest(&event, ".star").is_some() {
            return;
        }
        let id = closest(&event, "li").and_then(|row| row.get_attribute("data-id")?.parse::<i64>().ok());
        if let Some(id) = id {
            start_y.set_value(event.client_y());
            hold.set_value(Some(Timeout::new(HOLD_MS, move || {
                dragged.set(Some(id));
                let _ = window().navigator().vibrate_with_duration(30);
            })));
        }
    };
    let moved = move |event: PointerEvent| {
        if dragged.get_untracked().is_some() {
            move_dragged(event.client_y());
        } else if (event.client_y() - start_y.get_value()).abs() > MOVE_LIMIT {
            hold.set_value(None);
        }
    };
    // Una vez agarrado, el dedo mueve la tarjeta y no la lista: por eso no puede ser un aviso pasivo.
    Effect::new(move |_| {
        let Some(list) = list.get() else { return };
        let on_touch = Closure::<dyn Fn(TouchEvent)>::new(move |event: TouchEvent| {
            if let (Some(_), Some(touch)) = (dragged.get_untracked(), event.touches().get(0)) {
                event.prevent_default();
                move_dragged(touch.client_y());
            }
        })
        .into_js_value();
        let options = web_sys::AddEventListenerOptions::new();
        options.set_passive(false);
        let _ = list.add_event_listener_with_callback_and_add_event_listener_options(
            "touchmove",
            on_touch.unchecked_ref(),
            &options,
        );
    });

    let has_shortcuts = Memo::new(move |_| shortcuts.with(|list| !list.is_empty()));
    let rows = move || {
        shortcuts
            .get()
            .into_iter()
            .enumerate()
            .map(|(index, shortcut)| {
                let id = shortcut.id;
                let (reference, text) = (shortcut.reference.clone(), shortcut.text.clone());
                let title = format!("{} · {}", index + 1, shortcut.title);
                v! {
                    <li class="starred" class:dragged=move || dragged.get() == Some(id) data-id=id.to_string()>
                        <button
                            class="row"
                            on:click=move |_| {
                                if !just_dragged.get_value() {
                                    phone.use_shortcut(&shortcut);
                                }
                            }
                        >
                            <small>{title}</small>
                            " "
                            {text}
                        </button>
                        <Star reference=reference />
                    </li>
                }
            })
            .collect_view()
    };
    move || {
        if !has_shortcuts.get() {
            return v! { <p class="empty">"Marcá atajos con la estrella."</p> }.into_any();
        }
        v! {
            <p class="hint">"Mantené apretado y arrastrá para reordenar."</p>
            <ul
                id="control-atajos"
                node_ref=list
                on:pointerdown=press
                on:pointermove=moved
                on:pointerup=move |_| finish()
                on:pointercancel=move |_| finish()
                on:touchend=move |_| finish()
                on:contextmenu=move |event| event.prevent_default()
            >
                {rows}
            </ul>
        }
        .into_any()
    }
}
