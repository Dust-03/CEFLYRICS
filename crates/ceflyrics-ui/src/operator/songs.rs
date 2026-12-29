use ceflyrics_core::api::{Song, SongInput, SongSummary};
use ceflyrics_core::lan::MAX_SONG_RESULTS;
use ceflyrics_core::song_text::{label_name, to_song_text};
use ceflyrics_core::state::Slide;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};
use web_sys::{ScrollIntoViewOptions, ScrollLogicalPosition};

use super::{Console, ItemKind, PreviewItem, REMOVE_FAILED, Tab};
use crate::bridge::{self, call};

macro_rules! v { ($($t:tt)*) => { view! { class = "s-canciones", $($t)* } }; }

const EXAMPLE: &str =
    "Verso 1\nPrimera estrofa de la canción\n\nCoro\nEl coro va en su propio bloque\n// Nota solo para el retorno";

/// Trae a la vista el elemento elegido de una lista, si no se ve.
pub fn scroll_to(list: NodeRef<html::Ol>, index: Option<usize>) {
    let item = index.and_then(|index| list.get_untracked()?.children().item(index as u32));
    if let Some(item) = item {
        let options = ScrollIntoViewOptions::new();
        options.set_block(ScrollLogicalPosition::Nearest);
        item.scroll_into_view_with_scroll_into_view_options(&options);
    }
}

#[derive(Clone, Copy)]
struct Songs {
    console: Console,
    songs: RwSignal<Vec<SongSummary>>,
    song: RwSignal<Option<Song>>,
    selected: RwSignal<Option<usize>>,
    /// La letra que se está escribiendo, si hay una.
    form: RwSignal<Option<SongInput>>,
    /// La letra como se abrió, y lo que se quiso abrir mientras tenía cambios sin guardar.
    original: StoredValue<Option<SongInput>>,
    leaving: RwSignal<Option<Callback<()>>>,
    /// Sube con cada letra que se empieza: el formulario se arma de nuevo.
    form_rev: RwSignal<u32>,
    confirm_delete: RwSignal<bool>,
    remove_error: RwSignal<&'static str>,
    error: RwSignal<String>,
    slides: NodeRef<html::Ol>,
}

impl Songs {
    async fn refresh(self) {
        bridge::load(self.songs, "songs.list", json!([""])).await;
    }

    // Una letra con cambios no se pierde sin avisar.
    fn unless_dirty(self, action: impl Fn() + Send + Sync + 'static) {
        let form = self.form.get_untracked();
        if form.is_some() && form != self.original.get_value() {
            self.leaving.set(Some(Callback::new(move |()| action())));
        } else {
            action();
        }
    }

    fn discard(self) {
        self.form.set(None);
        if let Some(action) = self.leaving.get_untracked() {
            self.leaving.set(None);
            action.run(());
        }
    }

    fn open(self, id: i64) {
        self.unless_dirty(move || spawn_local(self.show(id)));
    }

    fn start_new(self) {
        self.unless_dirty(move || {
            self.song.set(None);
            self.edit(SongInput { id: None, title: String::new(), author: String::new(), text: String::new() });
        });
    }

    async fn show(self, id: i64) {
        self.song.set(call("songs.get", json!([id])).await.unwrap_or(None));
        self.selected.set(None);
        self.form.set(None);
        self.confirm_delete.set(false);
        self.remove_error.set("");
    }

    fn go_home(self) {
        // Una letra a medio escribir no se pierde por tocar el menú.
        if self.form.with_untracked(Option::is_some) {
            return;
        }
        self.close();
        spawn_local(self.refresh());
    }

    /// Vuelve a la lista.
    fn close(self) {
        self.unless_dirty(move || {
            self.form.set(None);
            self.song.set(None);
            self.selected.set(None);
            self.confirm_delete.set(false);
        });
    }

    fn focus_slides(self) {
        // Recién dibujadas: en el próximo cuadro ya se pueden enfocar.
        request_animation_frame(move || {
            if let Some(slides) = self.slides.get_untracked() {
                let _ = slides.focus();
            }
        });
    }

    fn edit(self, form: SongInput) {
        self.error.set(String::new());
        self.leaving.set(None);
        self.original.set_value(Some(form.clone()));
        self.form.set(Some(form));
        self.form_rev.update(|rev| *rev += 1);
    }

    fn save(self) {
        let Some(form) = self.form.get_untracked() else { return };
        spawn_local(async move {
            match call::<i64>("songs.save", json!([form])).await {
                Ok(id) => {
                    self.refresh().await;
                    self.show(id).await;
                    self.console.film_rev.update(|rev| *rev += 1);
                }
                Err(error) => self.error.set(error),
            }
        });
    }

    fn remove(self) {
        let Some(id) = self.song.with_untracked(|song| song.as_ref().map(|song| song.id)) else { return };
        spawn_local(async move {
            let removed = call::<Value>("songs.remove", json!([id])).await.is_ok();
            if removed {
                self.song.set(None);
            }
            self.remove_error.set(if removed { "" } else { REMOVE_FAILED });
            self.confirm_delete.set(false);
            self.refresh().await;
        });
    }

    fn item(self, index: usize) -> Option<PreviewItem> {
        self.song.with_untracked(|song| {
            let song = song.as_ref()?;
            Some(PreviewItem {
                kind: ItemKind::Song,
                key: Some(format!("song:{}:{index}", song.id)),
                slide: Slide {
                    body: song.slides.get(index)?.text.clone(),
                    title: String::new(),
                    theme: None,
                    media: None,
                },
            })
        })
    }

    fn select(self, index: usize) {
        self.selected.set(Some(index));
        if let Some(item) = self.item(index) {
            self.console.show_preview(item);
        }
        scroll_to(self.slides, Some(index));
    }

    fn to_air(self, index: usize) {
        if let Some(item) = self.item(index) {
            self.console.send_to_air(item);
        }
    }

    // Si la que se deja está al aire, la que sigue también sale.
    fn move_slide(self, forward: bool) {
        let count = self.song.with_untracked(|song| song.as_ref().map_or(0, |song| song.slides.len()));
        if count == 0 {
            return;
        }
        let selected = self.selected.get_untracked();
        let next = match (selected, forward) {
            (None, _) => 0,
            (Some(index), true) => (index + 1).min(count - 1),
            (Some(index), false) => index.saturating_sub(1),
        };
        if Some(next) == selected {
            return;
        }
        let key = selected.and_then(|index| self.item(index)?.key);
        let follows_air = key.is_some_and(|key| untrack(|| self.console.is_on_air(&key)));
        self.select(next);
        if follows_air {
            self.to_air(next);
        }
    }

    fn on_key(self, event: web_sys::KeyboardEvent) {
        match event.key().as_str() {
            key @ ("ArrowDown" | "ArrowRight" | "ArrowUp" | "ArrowLeft") => {
                event.prevent_default();
                self.move_slide(key == "ArrowDown" || key == "ArrowRight");
            }
            "Enter" => {
                if let Some(index) = self.selected.get_untracked() {
                    event.prevent_default();
                    self.to_air(index);
                }
            }
            _ => {}
        }
    }
}

#[component]
pub fn SongsPanel() -> impl IntoView {
    let console = expect_context::<Console>();
    let state = Songs {
        console,
        songs: RwSignal::new(Vec::new()),
        song: RwSignal::new(None),
        selected: RwSignal::new(None),
        form: RwSignal::new(None),
        original: StoredValue::new(None),
        leaving: RwSignal::new(None),
        form_rev: RwSignal::new(0),
        confirm_delete: RwSignal::new(false),
        remove_error: RwSignal::new(""),
        error: RwSignal::new(String::new()),
        slides: NodeRef::new(),
    };
    let Songs { songs, song, selected, form, .. } = state;
    // Al importar se vuelve a pedir la lista, sin tocar lo que está abierto o a medio escribir.
    Effect::new(move |_| {
        console.library_rev.track();
        spawn_local(state.refresh());
    });
    console.on_home(Tab::Songs, move || state.go_home());
    // Un atajo puede pedir abrir una canción desde otro menú.
    Effect::new(move |_| {
        if let Some(id) = console.open_song.get() {
            console.open_song.set(None);
            state.unless_dirty(move || {
                spawn_local(async move {
                    state.show(id).await;
                    state.focus_slides();
                });
            });
        }
    });
    // La tira y las flechas también pasan diapositivas: la lista las sigue.
    Effect::new(move |_| {
        let key = console.preview.with(|item| item.as_ref().and_then(|item| item.key.clone()));
        let Some((id, index)) = key.as_deref().and_then(|key| key.strip_prefix("song:")?.split_once(':')) else {
            return;
        };
        let (id, index) = (id.parse::<i64>().ok(), index.parse::<usize>().ok());
        if id == song.with_untracked(|song| song.as_ref().map(|song| song.id)) && index != selected.get_untracked() {
            selected.set(index);
            scroll_to(state.slides, index);
        }
    });

    let list = move || {
        let items = songs.get();
        if items.is_empty() {
            return v! { <li class="empty">"Todavía no hay canciones"</li> }.into_any();
        }
        let more = (items.len() >= MAX_SONG_RESULTS).then(|| {
            v! {
                <li class="hint more">
                    {format!("La lista muestra hasta {MAX_SONG_RESULTS} canciones. Si no ves la que buscás, escribí su título o parte de la letra en el buscador de arriba.")}
                </li>
            }
        });
        let rows = items
            .into_iter()
            .map(|item| {
                let id = item.id;
                let active = move || song.with(|song| song.as_ref().is_some_and(|song| song.id == id));
                v! {
                    <li>
                        <button class="song" class:active=active on:click=move |_| state.open(id)>
                            <strong>{item.title}</strong>
                            {(!item.author.is_empty()).then(|| v! { <small>{item.author}</small> })}
                        </button>
                    </li>
                }
            })
            .collect_view();
        (rows, more).into_any()
    };
    let is_editing = Memo::new(move |_| form.with(Option::is_some));

    v! {
        <div class="panel" class:deep=move || is_editing.get() || song.with(Option::is_some)>
            <div class="top">
                <button id="cancion-volver" class="back" on:click=move |_| state.close()>"‹ Canciones"</button>
                <button id="cancion-nueva" class="primary" on:click=move |_| state.start_new()>"+ Nueva canción"</button>
            </div>
            <div class="list">
                <ul>{list}</ul>
            </div>

            <div class="detail">
                {move || {
                    if is_editing.get() {
                        state.form_rev.track();
                        view! { <SongForm state=state /> }.into_any()
                    } else if let Some(song) = song.get() {
                        view! { <SongSlides state=state song=song /> }.into_any()
                    } else {
                        v! {
                            <div class="welcome">
                                <p>"Elegí una canción de la lista, buscala arriba o agregá una nueva pegando la letra."</p>
                            </div>
                        }
                            .into_any()
                    }
                }}
            </div>
        </div>
    }
}

#[component]
fn SongForm(state: Songs) -> impl IntoView {
    let Songs { form, error, leaving, .. } = state;
    let start = form.get_untracked().unwrap_or(SongInput {
        id: None,
        title: String::new(),
        author: String::new(),
        text: String::new(),
    });
    let set = move |change: Box<dyn FnOnce(&mut SongInput)>| {
        form.update_untracked(|form| {
            if let Some(form) = form {
                change(form);
            }
        });
    };
    v! {
        <div class="form">
            <h2>{if start.id.is_some() { "Editar canción" } else { "Nueva canción" }}</h2>
            <input
                id="cancion-titulo"
                type="text"
                placeholder="Título"
                prop:value=start.title
                on:input:target=move |event| set(Box::new(move |form| form.title = event.target().value()))
            />
            <input
                id="cancion-autor"
                type="text"
                placeholder="Autor (opcional)"
                prop:value=start.author
                on:input:target=move |event| set(Box::new(move |form| form.author = event.target().value()))
            />
            <textarea
                id="cancion-letra"
                placeholder=EXAMPLE
                prop:value=start.text
                on:input:target=move |event| set(Box::new(move |form| form.text = event.target().value()))
            ></textarea>
            <p class="hint">
                "Dejá una línea en blanco entre diapositivas. Podés empezar un bloque con Coro, Verso 2 o Puente. Las líneas con // solo se ven en el retorno."
            </p>
            {move || {
                let error = error.get();
                (!error.is_empty()).then(|| v! { <p id="cancion-error" class="error">{error}</p> })
            }}
            {move || {
                leaving.with(Option::is_some).then(|| {
                    v! {
                        <div class="actions" role="alert">
                            <span>"Hay cambios sin guardar."</span>
                            <button id="cancion-descartar" class="live" on:click=move |_| state.discard()>"Descartarlos"</button>
                            <button id="cancion-seguir" on:click=move |_| leaving.set(None)>"Seguir escribiendo"</button>
                        </div>
                    }
                })
            }}
            <div class="actions">
                <button id="cancion-guardar" class="primary" on:click=move |_| state.save()>"Guardar"</button>
                <button on:click=move |_| form.set(None)>"Cancelar"</button>
            </div>
        </div>
    }
}

#[component]
fn SongSlides(state: Songs, song: Song) -> impl IntoView {
    let Songs { console, selected, confirm_delete, remove_error, .. } = state;
    let reference = StoredValue::new(format!("song:{}", song.id));
    let is_saved = move || reference.with_value(|reference| console.is_saved(reference));
    let last = song.slides.len().saturating_sub(1);
    let form = SongInput {
        id: Some(song.id),
        title: song.title.clone(),
        author: song.author.clone(),
        text: to_song_text(&song.slides),
    };
    let slides = song
        .slides
        .iter()
        .enumerate()
        .map(|(index, slide)| {
            let key = format!("song:{}:{index}", song.id);
            v! {
                <li class:selected=move || selected.get() == Some(index) class:on-air=move || console.is_on_air(&key)>
                    <button class="slide" on:click=move |_| state.select(index) on:dblclick=move |_| state.to_air(index)>
                        <span class="label">{label_name(&slide.label)}</span>
                        <span class="text">{slide.text.clone()}</span>
                    </button>
                </li>
            }
        })
        .collect_view();
    let delete = move || {
        if confirm_delete.get() {
            v! {
                <button id="cancion-borrar-si" class="live" on:click=move |_| state.remove()>"Sí, borrar"</button>
                <button on:click=move |_| confirm_delete.set(false)>"No"</button>
            }
            .into_any()
        } else {
            v! { <button id="cancion-borrar" on:click=move |_| confirm_delete.set(true)>"Borrar"</button> }.into_any()
        }
    };

    v! {
        <div class="head">
            <div>
                <h3>{song.title.clone()}</h3>
                {(!song.author.is_empty()).then(|| v! { <small>{song.author.clone()}</small> })}
                {move || {
                    let error = remove_error.get();
                    (!error.is_empty()).then(|| v! { <p class="error" role="alert">{error}</p> })
                }}
            </div>
            <div class="head-tools">
                <div class="slide-navigation" aria-label="Navegar diapositivas">
                    <button
                        id="cancion-anterior"
                        aria-label="Diapositiva anterior"
                        title="Anterior (←)"
                        disabled=move || selected.get().unwrap_or(0) == 0
                        on:click=move |_| state.move_slide(false)
                    >
                        "←"
                    </button>
                    <button
                        id="cancion-siguiente"
                        aria-label="Diapositiva siguiente"
                        title="Siguiente (→)"
                        disabled=move || selected.get().is_some_and(|index| index >= last)
                        on:click=move |_| state.move_slide(true)
                    >
                        "→"
                    </button>
                </div>
                <div class="actions">
                    <button
                        id="cancion-atajo"
                        class:primary=is_saved
                        on:click=move |_| reference.with_value(|reference| console.toggle_shortcut(reference))
                    >
                        {move || if is_saved() { "★ En atajos" } else { "☆ Atajo" }}
                    </button>
                    <button id="cancion-editar" on:click=move |_| state.edit(form.clone())>"Editar"</button>
                    {delete}
                </div>
            </div>
        </div>
        <ol id="cancion-diapositivas" class="slides" tabindex="0" node_ref=state.slides on:keydown=move |event| state.on_key(event)>
            {slides}
        </ol>
    }
}
