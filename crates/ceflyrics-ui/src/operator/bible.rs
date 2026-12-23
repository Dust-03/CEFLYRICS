use std::time::Duration;

use ceflyrics_core::api::{BibleBook, BibleInfo, BibleSearchResult, BibleVerse};
use ceflyrics_core::bible_groups::{TESTAMENTS, book_group};
use ceflyrics_core::state::Slide;
use ceflyrics_core::verse_parts::verse_parts;
use gloo_timers::callback::Timeout;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

use super::{Console, ItemKind, PreviewItem, Tab};
use crate::bridge::{self, call};

macro_rules! v { ($($t:tt)*) => { view! { class = "s-biblia", $($t)* } }; }

const SEARCH_DELAY: Duration = Duration::from_millis(90);

#[derive(Clone, Copy)]
struct Bible {
    console: Console,
    bibles: RwSignal<Vec<BibleInfo>>,
    version: RwSignal<String>,
    books: RwSignal<Vec<BibleBook>>,
    query: RwSignal<String>,
    book: RwSignal<Option<i64>>,
    chapter: RwSignal<Option<i64>>,
    chapter_ids: RwSignal<Vec<i64>>,
    current_id: RwSignal<Option<i64>>,
    current_part: RwSignal<usize>,
    /// Con un capítulo ya abierto, el operador puede volver a la grilla de capítulos.
    picking: RwSignal<bool>,
    verses: RwSignal<Vec<BibleVerse>>,
    selected: RwSignal<Option<usize>>,
    /// Sube con cada pedido: lo que llega de uno viejo se descarta.
    run: StoredValue<u32>,
    typing: StoredValue<Option<Timeout>, LocalStorage>,
    list: NodeRef<html::Ol>,
    search_box: NodeRef<html::Input>,
}

impl Bible {
    fn new(console: Console) -> Self {
        Self {
            console,
            bibles: RwSignal::new(Vec::new()),
            version: RwSignal::new("RV1909".into()),
            books: RwSignal::new(Vec::new()),
            query: RwSignal::new(String::new()),
            book: RwSignal::new(None),
            chapter: RwSignal::new(None),
            chapter_ids: RwSignal::new(Vec::new()),
            current_id: RwSignal::new(None),
            current_part: RwSignal::new(0),
            picking: RwSignal::new(false),
            verses: RwSignal::new(Vec::new()),
            selected: RwSignal::new(None),
            run: StoredValue::new(0),
            typing: StoredValue::new_local(None),
            list: NodeRef::new(),
            search_box: NodeRef::new(),
        }
    }

    fn next_run(self) -> u32 {
        self.typing.set_value(None);
        self.run.update_value(|run| *run += 1);
        self.run.get_value()
    }

    fn show(self, verses: Vec<BibleVerse>, chapter_ids: Vec<i64>, current: Option<i64>) {
        self.verses.set(verses);
        self.chapter_ids.set(chapter_ids);
        self.current_id.set(current);
        self.current_part.set(0);
        self.selected.set(None);
    }

    async fn refresh(self) {
        let run = self.next_run();
        let is_old = || self.run.get_value() != run;
        let code = self.version.get_untracked();
        let text = self.query.with_untracked(|query| query.trim().to_string());
        if !text.is_empty() {
            let Ok(result) = call("bible.search", json!([code, text])).await else { return };
            if is_old() {
                return;
            }
            match result {
                BibleSearchResult::Reference { book, chapter, verses } => {
                    self.book.set(Some(book));
                    self.chapter.set(Some(chapter));
                    let ids = call("bible.chapter-verse-ids", json!([code, book, chapter])).await.unwrap_or_default();
                    if is_old() {
                        return;
                    }
                    let first = verses.first().map(|verse| verse.vid);
                    self.show(verses, ids, first);
                }
                BibleSearchResult::Text { book, verses } => {
                    self.book.set(book);
                    self.chapter.set(None);
                    self.show(verses, Vec::new(), None);
                }
            }
        } else if let (Some(book), Some(chapter)) = (self.book.get_untracked(), self.chapter.get_untracked()) {
            let verses: Vec<BibleVerse> = call("bible.chapter", json!([code, book, chapter])).await.unwrap_or_default();
            if !is_old() {
                let ids = verses.iter().map(|verse| verse.vid).collect();
                self.show(verses, ids, None);
            }
        } else {
            self.show(Vec::new(), Vec::new(), None);
        }
    }

    fn on_type(self) {
        self.typing.set_value(Some(Timeout::new(SEARCH_DELAY.as_millis() as u32, move || {
            spawn_local(self.refresh());
        })));
    }

    fn go_home(self) {
        self.choose_book(None);
        if let Some(input) = self.search_box.get_untracked() {
            let _ = input.focus();
        }
    }

    fn choose_book(self, book: Option<i64>) {
        self.next_run();
        self.query.set(String::new());
        self.book.set(book);
        self.chapter.set(None);
        self.picking.set(false);
        self.show(Vec::new(), Vec::new(), None);
    }

    fn focus_list(self) {
        if let Some(list) = self.list.get_untracked() {
            let _ = list.focus();
        }
    }

    fn choose_chapter(self, chapter: i64) {
        self.query.set(String::new());
        self.chapter.set(Some(chapter));
        self.picking.set(false);
        spawn_local(async move {
            self.refresh().await;
            self.focus_list();
        });
    }

    fn choose_verse(self, vid: i64) {
        spawn_local(async move {
            let run = self.next_run();
            let Some(verse) = self.fetch_verse(vid).await else { return };
            if self.run.get_value() == run {
                self.verses.set(vec![verse.clone()]);
                self.show_verse(&verse, 0);
                self.focus_list();
            }
        });
    }

    async fn fetch_verse(self, vid: i64) -> Option<BibleVerse> {
        let visible = self.verses.with_untracked(|verses| verses.iter().find(|verse| verse.vid == vid).cloned());
        if visible.is_some() {
            return visible;
        }
        call("bible.verse", json!([self.version.get_untracked(), vid])).await.ok().flatten()
    }

    fn navigation_ids(self) -> Vec<i64> {
        let ids = self.chapter_ids.get();
        if ids.is_empty() { self.verses.with(|verses| verses.iter().map(|verse| verse.vid).collect()) } else { ids }
    }

    // De versículo en versículo, y dentro de uno largo, de parte en parte. Si lo que se deja está al aire,
    // lo que sigue también sale.
    async fn navigate(self, forward: bool) {
        let ids = untrack(|| self.navigation_ids());
        if ids.is_empty() {
            return;
        }
        let selected = self.selected.get_untracked();
        let from = self
            .current_id
            .get_untracked()
            .or_else(|| self.verses.with_untracked(|verses| Some(verses.get(selected?)?.vid)));
        let follows_air = from.is_some_and(|vid| untrack(|| self.console.is_on_air(&format!("bible:{vid}"))));
        let run = self.next_run();
        let current = match from {
            Some(vid) => self.fetch_verse(vid).await,
            None => None,
        };
        if self.run.get_value() != run {
            return;
        }
        let part = self.current_part.get_untracked();
        let go = |verse: BibleVerse, part: usize| {
            self.show_verse(&verse, part);
            if follows_air {
                self.console.send_to_air(self.item(&verse, part));
            }
        };
        if let Some(verse) = current {
            let parts = verse_parts(&verse.text).len();
            if forward && part + 1 < parts {
                return go(verse, part + 1);
            }
            if !forward && part > 0 {
                return go(verse, part - 1);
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
        if self.run.get_value() != run {
            return;
        }
        if !self.verses.with_untracked(|verses| verses.iter().any(|item| item.vid == vid)) {
            self.verses.set(vec![verse.clone()]);
        }
        let part = if forward { 0 } else { verse_parts(&verse.text).len().saturating_sub(1) };
        go(verse, part);
        self.focus_list();
    }

    fn item(self, verse: &BibleVerse, part: usize) -> PreviewItem {
        let version = self.version.get_untracked();
        PreviewItem {
            kind: ItemKind::Bible,
            key: Some(format!("bible:{}", verse.vid)),
            slide: Slide {
                body: verse_parts(&verse.text).into_iter().nth(part).unwrap_or_else(|| verse.text.clone()),
                title: format!("{} · {version}", verse.label),
                theme: None,
                media: None,
            },
        }
    }

    fn show_verse(self, verse: &BibleVerse, part: usize) {
        let index = self.verses.with_untracked(|verses| verses.iter().position(|item| item.vid == verse.vid));
        self.selected.set(index);
        self.current_id.set(Some(verse.vid));
        self.current_part.set(part);
        self.console.show_preview(self.item(verse, part));
        super::songs::scroll_to(self.list, index);
    }

    fn select(self, index: usize) {
        if let Some(verse) = self.verses.with_untracked(|verses| verses.get(index).cloned()) {
            self.show_verse(&verse, 0);
        }
    }

    fn on_list_key(self, event: web_sys::KeyboardEvent) {
        if self.verses.with_untracked(Vec::is_empty) {
            return;
        }
        match event.key().as_str() {
            key @ ("ArrowDown" | "ArrowRight" | "ArrowUp" | "ArrowLeft") => {
                event.prevent_default();
                spawn_local(self.navigate(key == "ArrowDown" || key == "ArrowRight"));
            }
            "Enter" => {
                let selected = self.selected.get_untracked();
                let verse = self.verses.with_untracked(|verses| verses.get(selected?).cloned());
                if let Some(verse) = verse {
                    event.prevent_default();
                    self.console.send_to_air(self.item(&verse, self.current_part.get_untracked()));
                }
            }
            _ => {}
        }
    }
}

// El número no se separa del nombre: "1 Tesalonicenses" no se parte en dos renglones.
fn keep_together(name: &str) -> String {
    match name.split_once(' ') {
        Some((number, rest)) if number.len() == 1 && number.as_bytes()[0].is_ascii_digit() => {
            format!("{number}\u{a0}{rest}")
        }
        _ => name.to_string(),
    }
}

#[component]
pub fn BiblePanel() -> impl IntoView {
    let console = expect_context::<Console>();
    let bible = Bible::new(console);
    let Bible { bibles, version, books, query, book, chapter, chapter_ids, picking, verses, selected, .. } = bible;

    // Al importar o borrar una Biblia puede faltar la que se estaba usando.
    Effect::new(move |_| {
        console.library_rev.track();
        spawn_local(async move {
            bridge::load(bibles, "bible.list", json!([])).await;
            let codes = bibles.with_untracked(|list| list.iter().map(|bible| bible.code.clone()).collect::<Vec<_>>());
            if let Some(first) = codes.first().filter(|_| !codes.contains(&version.get_untracked())) {
                version.set(first.clone());
            }
        });
    });
    // Cambiar de versión repite lo que se estaba viendo.
    Effect::new(move |_| {
        console.library_rev.track();
        let code = version.get();
        spawn_local(async move {
            bridge::load(books, "bible.books", json!([code])).await;
            bible.refresh().await;
        });
    });
    console.on_home(Tab::Bible, move || bible.go_home());

    let testaments = TESTAMENTS
        .iter()
        .map(|testament| {
            let (from, to) = (i64::from(testament.from), i64::from(testament.to));
            let list = move || {
                let books = books.get().into_iter().filter(|item| (from..=to).contains(&item.book));
                books
                    .map(|item| {
                        let group = book_group(item.book as u8);
                        let number = item.book;
                        let is_long = item.name.chars().count() > 12;
                        v! {
                            <button
                                class="book"
                                class:active=move || book.get() == Some(number)
                                class:long=is_long
                                style=format!("--group: var(--g-{})", group.id)
                                title=format!("{} · {}", item.name, group.name)
                                data-book=number.to_string()
                                on:click=move |_| bible.choose_book(Some(number))
                            >
                                {keep_together(&item.name)}
                            </button>
                        }
                    })
                    .collect_view()
            };
            v! {
                <section>
                    <h3>{testament.name}</h3>
                    <div class="grid">{list}</div>
                </section>
            }
        })
        .collect_view();

    let current_book =
        Memo::new(move |_| books.with(|books| books.iter().find(|item| Some(item.book) == book.get()).cloned()));
    let only_verse = Memo::new(move |_| verses.with(|verses| (verses.len() == 1).then(|| verses[0].vid)));
    let picker = move || {
        current_book.get().map(|current| {
            let head = move || match chapter.get() {
                None => v! { <span class="step">"Elegí el capítulo"</span> }.into_any(),
                Some(number) => v! {
                    {(only_verse.get().is_some() && !picking.get()).then(|| {
                        v! { <button class="link" on:click=move |_| bible.choose_chapter(number)>"Todo el capítulo"</button> }
                    })}
                    <button
                        class="link"
                        aria-expanded=move || picking.get().to_string()
                        on:click=move |_| picking.update(|picking| *picking = !*picking)
                    >
                        {move || if picking.get() { "Volver a los versículos" } else { "Otro capítulo" }}
                    </button>
                }
                .into_any(),
            };
            let chapters = current.chapters;
            let tiles = move || {
                if chapter.get().is_none() || picking.get() {
                    let numbers = (1..=chapters)
                        .map(|number| {
                            v! {
                                <button
                                    class:active=move || chapter.get() == Some(number)
                                    data-chapter=number.to_string()
                                    on:click=move |_| bible.choose_chapter(number)
                                >
                                    {number}
                                </button>
                            }
                        })
                        .collect_view();
                    let roomy = move || verses.with(Vec::is_empty);
                    v! { <div class="tiles" class:roomy=roomy role="group" aria-label="Capítulos">{numbers}</div> }.into_any()
                } else {
                    let ids = chapter_ids.get();
                    (!ids.is_empty())
                        .then(|| {
                            let numbers = ids
                                .into_iter()
                                .map(|vid| {
                                    let number = vid % 1000;
                                    let active = move || only_verse.get() == Some(vid);
                                    v! {
                                        <button
                                            class:active=active
                                            aria-label=format!("Versículo {number}")
                                            aria-pressed=move || active().to_string()
                                            data-verse-number=number.to_string()
                                            on:click=move |_| bible.choose_verse(vid)
                                        >
                                            {number}
                                        </button>
                                    }
                                })
                                .collect_view();
                            v! { <div class="tiles" role="group" aria-label="Versículos">{numbers}</div> }
                        })
                        .into_any()
                }
            };
            v! {
                <div class="picker">
                    <div class="picker-head">
                        <span class="ref">
                            {current.name.clone()}
                            {move || chapter.get().map(|number| v! { <span class="ref-chapter">{number}</span> })}
                        </span>
                        {head}
                    </div>
                    {tiles}
                </div>
            }
        })
    };

    // Dónde está parado: qué versículo de los que se recorren, y qué parte.
    let place = Memo::new(move |_| {
        let ids = bible.navigation_ids();
        let current = bible.current_id.get();
        let index = current.and_then(|vid| ids.iter().position(|id| *id == vid));
        let parts = verses.with(|verses| {
            verses.iter().find(|verse| Some(verse.vid) == current).map_or(0, |verse| verse_parts(&verse.text).len())
        });
        let part = bible.current_part.get();
        let can_go_back = part > 0 || index.is_some_and(|index| index > 0);
        let can_go_on = part + 1 < parts || index.map_or(!ids.is_empty(), |index| index + 1 < ids.len());
        (!ids.is_empty(), can_go_back, can_go_on)
    });

    let results = move || {
        let list = verses.get();
        if list.is_empty() {
            let message = move || {
                let text = query.with(|query| query.trim().to_string());
                if text.is_empty() {
                    "Elegí un libro o escribí una cita o una palabra".to_string()
                } else {
                    format!("No se encontró «{text}» en {}", version.get())
                }
            };
            return v! { <li class="empty">{message}</li> }.into_any();
        }
        let code = version.get_untracked();
        list.into_iter()
            .enumerate()
            .map(|(index, verse)| {
                let reference = StoredValue::new(format!("verse:{code}:{}", verse.vid));
                let is_saved = move || reference.with_value(|reference| console.is_saved(reference));
                let star_label = move || if is_saved() { "Quitar de atajos" } else { "Guardar en atajos" };
                let key = format!("bible:{}", verse.vid);
                let (label, text) = (verse.label.clone(), verse.text.clone());
                v! {
                    <li class:selected=move || selected.get() == Some(index) class:on-air=move || console.is_on_air(&key)>
                        <button
                            class="verse"
                            on:click=move |_| bible.select(index)
                            on:dblclick=move |_| console.send_to_air(bible.item(&verse, 0))
                        >
                            <span class="label">{label.clone()}</span>
                            <span>{text}</span>
                        </button>
                        <button
                            class="star"
                            class:on=is_saved
                            data-atajo=label
                            aria-label=star_label
                            title=star_label
                            on:click=move |_| reference.with_value(|reference| console.toggle_shortcut(reference))
                        >
                            {move || if is_saved() { "★" } else { "☆" }}
                        </button>
                    </li>
                }
            })
            .collect_view()
            .into_any()
    };

    let on_search_key = move |event: web_sys::KeyboardEvent| {
        if event.key() != "Enter" {
            return;
        }
        event.prevent_default();
        spawn_local(async move {
            bible.refresh().await;
            if !verses.with_untracked(Vec::is_empty) {
                bible.select(0);
                bible.focus_list();
            }
        });
    };

    v! {
        <div class="panel">
            <div class="search">
                <input
                    id="biblia-buscar"
                    type="search"
                    placeholder="Cita o palabra: jn 3 16, amor…"
                    node_ref=bible.search_box
                    prop:value=query
                    on:input:target=move |event| {
                        query.set(event.target().value());
                        bible.on_type();
                    }
                    on:keydown=on_search_key
                />
                <select id="biblia-version" aria-label="Versión" on:change:target=move |event| version.set(event.target().value())>
                    {move || {
                        bibles.get().into_iter().map(|bible| {
                            let code = bible.code.clone();
                            v! { <option value=bible.code.clone() prop:selected=move || version.get() == code>{bible.code.clone()}</option> }
                        }).collect_view()
                    }}
                </select>
            </div>

            <div class="body">
                <nav class="books" aria-label="Libros">{testaments}</nav>
                <div class="reader">
                    {picker}
                    <Show when=move || place.get().0>
                        {move || v! {
                            <div class="verse-navigation" aria-label="Navegar versículos">
                                <button
                                    id="biblia-anterior"
                                    aria-label="Versículo anterior"
                                    title="Anterior (←)"
                                    disabled=move || !place.get().1
                                    on:click=move |_| spawn_local(bible.navigate(false))
                                >
                                    "←"
                                </button>
                                <button
                                    id="biblia-siguiente"
                                    aria-label="Versículo siguiente"
                                    title="Siguiente (→)"
                                    disabled=move || !place.get().2
                                    on:click=move |_| spawn_local(bible.navigate(true))
                                >
                                    "→"
                                </button>
                            </div>
                        }}
                    </Show>
                    <ol id="biblia-versos" class="verses" tabindex="0" node_ref=bible.list on:keydown=move |event| bible.on_list_key(event)>
                        {results}
                    </ol>
                </div>
            </div>
        </div>
    }
}
