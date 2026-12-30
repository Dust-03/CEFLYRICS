//! Agregar varios atajos de una vez: se busca, se marca, se busca otra cosa y se sigue marcando.

use std::time::Duration;

use ceflyrics_core::api::{BibleSearchResult, SongSummary};
use gloo_timers::callback::Timeout;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

use super::Console;
use super::bible::Bible;
use crate::bridge::call;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-atajos", $($t)* } }; }

const SEARCH_DELAY: Duration = Duration::from_millis(150);

/// Algo que se puede guardar: su nombre en atajos y lo que se lee en la lista.
#[derive(Clone, PartialEq)]
struct Choice {
    reference: String,
    title: String,
    text: String,
}

#[derive(Clone, Default, PartialEq)]
struct Found {
    songs: Vec<Choice>,
    verses: Vec<Choice>,
    /// Lo que se pidió y no está.
    unknown: Vec<String>,
}

fn add_new(list: &mut Vec<Choice>, more: impl IntoIterator<Item = Choice>) {
    for item in more {
        if !list.iter().any(|known| known.reference == item.reference) {
            list.push(item);
        }
    }
}

fn split(text: &str) -> Vec<String> {
    text.split(['\n', ';']).map(str::trim).filter(|piece| !piece.is_empty()).map(String::from).collect()
}

// Una sola cosa se busca también por palabra. En una lista, lo que no es una cita es una canción:
// si no, cada renglón traería cientos de versículos que solo comparten una palabra.
async fn find(text: String, version: String) -> Found {
    let mut pieces = split(&text);
    let is_list = pieces.len() > 1;
    if pieces.is_empty() {
        pieces.push(String::new());
    }
    let mut found = Found::default();
    for piece in pieces {
        let answer = call("bible.search", json!([version, piece])).await.ok();
        let is_reference = matches!(answer, Some(BibleSearchResult::Reference { .. }));
        let verses = match answer {
            Some(BibleSearchResult::Reference { verses, .. }) => verses,
            Some(BibleSearchResult::Text { verses, .. }) if !is_list => verses,
            _ => Vec::new(),
        };
        let songs: Vec<SongSummary> = if is_list && is_reference {
            Vec::new()
        } else {
            call("songs.list", json!([piece])).await.unwrap_or_default()
        };
        if songs.is_empty() && verses.is_empty() && !piece.is_empty() {
            found.unknown.push(piece);
        }
        let songs = songs.into_iter().map(|song| Choice {
            reference: format!("song:{}", song.id),
            title: song.title,
            text: if song.line.is_empty() { song.author } else { song.line },
        });
        add_new(&mut found.songs, songs);
        let verses = verses.into_iter().map(|verse| Choice {
            reference: format!("verse:{version}:{}", verse.vid),
            title: verse.label,
            text: verse.text,
        });
        add_new(&mut found.verses, verses);
    }
    found
}

#[component]
pub fn AddMany(close: Callback<()>) -> impl IntoView {
    let console = expect_context::<Console>();
    let version = expect_context::<Bible>().version;
    let query = RwSignal::new(String::new());
    let found = RwSignal::new(Found::default());
    let chosen = RwSignal::new(Vec::<Choice>::new());
    let error = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let typing = StoredValue::new_local(None::<Timeout>);
    // Sube con cada búsqueda: lo que llega de una vieja se descarta.
    let run = StoredValue::new(0u32);

    Effect::new(move |before: Option<()>| {
        let (text, version) = (query.get(), version.get());
        run.update_value(|run| *run += 1);
        let mine = run.get_value();
        let search = move || {
            spawn_local(async move {
                let result = find(text, version).await;
                if run.try_get_value() == Some(mine) {
                    found.set(result);
                }
            });
        };
        // La primera, que muestra todas las canciones, sale en el momento.
        match before {
            None => search(),
            Some(()) => typing.set_value(Some(Timeout::new(SEARCH_DELAY.as_millis() as u32, search))),
        }
    });
    let search_box = NodeRef::<html::Textarea>::new();
    search_box.on_load(|input| {
        let _ = input.focus();
    });

    let is_chosen = move |reference: &str| chosen.with(|list| list.iter().any(|item| item.reference == reference));
    let unmark = move |reference: &str| chosen.update(|list| list.retain(|item| item.reference != reference));
    let add = move |_| {
        let list: Vec<String> = chosen.with_untracked(|list| list.iter().map(|item| item.reference.clone()).collect());
        busy.set(true);
        spawn_local(async move {
            let saved = call::<()>("shortcuts.add-many", json!([list])).await;
            busy.set(false);
            match saved {
                Ok(()) => {
                    // La barra de arriba muestra un tipo por vez: pasa al de lo recién guardado.
                    if let Some(first) = list.first() {
                        console.bar_type.set(Some(console.reference_type(first)));
                    }
                    close.run(());
                }
                Err(message) => error.set(message),
            }
        });
    };

    let row = move |item: Choice| {
        let reference = StoredValue::new(item.reference.clone());
        let is_saved = move || reference.with_value(|reference| console.is_saved(reference));
        let (title, text, whole) = (item.title.clone(), item.text.clone(), item.text.clone());
        v! {
            <li>
                <label class:saved=is_saved title=whole>
                    <input
                        type="checkbox"
                        data-elegir=item.reference.clone()
                        disabled=is_saved
                        prop:checked=move || is_saved() || reference.with_value(|reference| is_chosen(reference))
                        on:change:target=move |event| {
                            if event.target().checked() {
                                chosen.update(|list| add_new(list, [item.clone()]));
                            } else {
                                unmark(&item.reference);
                            }
                        }
                    />
                    <strong>{title}</strong>
                    {(!text.is_empty()).then(|| v! { <span>{text}</span> })}
                    {move || is_saved().then(|| v! { <small>"Ya está"</small> })}
                </label>
            </li>
        }
    };
    let group = move |name: String, id: &'static str, items: Vec<Choice>| {
        (!items.is_empty()).then(|| {
            let all = StoredValue::new(items.clone());
            // Las que ya son atajos no cuentan.
            let free = move || {
                let mut items = all.get_value();
                items.retain(|item| !console.is_saved(&item.reference));
                items
            };
            let all_marked = Memo::new(move |_| free().iter().all(|item| is_chosen(&item.reference)));
            let toggle = move |_| {
                let items = untrack(free);
                if all_marked.get_untracked() {
                    chosen.update(|list| list.retain(|known| !items.contains(known)));
                } else {
                    chosen.update(|list| add_new(list, items));
                }
            };
            v! {
                <section id=id>
                    <h3>
                        {name}
                        <button on:click=toggle disabled=move || free().is_empty()>
                            {move || if all_marked.get() && !free().is_empty() { "Desmarcar todos" } else { "Marcar todos" }}
                        </button>
                    </h3>
                    <ul>{items.into_iter().map(row).collect_view()}</ul>
                </section>
            }
        })
    };
    let results = move || {
        let Found { songs, verses, unknown } = found.get();
        let nothing = songs.is_empty() && verses.is_empty() && unknown.is_empty();
        v! {
            {(!unknown.is_empty()).then(|| v! { <p class="error" role="status">{format!("No se encontró: {}", unknown.join("; "))}</p> })}
            {nothing.then(|| v! { <p class="empty">"Todavía no hay canciones. Escribí una cita para agregar versículos."</p> })}
            {group("Canciones".into(), "varios-canciones", songs)}
            {group(format!("Versículos ({})", version.get_untracked()), "varios-versiculos", verses)}
        }
    };
    let chips = move || {
        let list = chosen.get();
        (!list.is_empty()).then(|| {
            let chips = list
                .into_iter()
                .map(|item| {
                    let label = format!("Quitar {}", item.title);
                    v! {
                        <button aria-label=label.clone() title=label on:click=move |_| unmark(&item.reference)>
                            {item.title.clone()}
                            " ×"
                        </button>
                    }
                })
                .collect_view();
            v! { <div class="chips" id="varios-elegidos" role="group" aria-label="Elegidos">{chips}</div> }
        })
    };
    let count = move || chosen.with(Vec::len);

    v! {
        <div class="many" id="varios">
            <div class="ask">
                <textarea
                    id="varios-buscar"
                    rows="2"
                    aria-label="Buscar qué agregar"
                    placeholder="Juan 3:16; Salmos 23:1-6; un título o parte de la letra"
                    node_ref=search_box
                    bind:value=query
                ></textarea>
                <p>"Marcá lo que quieras y buscá otra cosa: lo marcado queda. Para pedir varias juntas, separalas con punto y coma o escribí una por renglón."</p>
            </div>
            <div class="results">{results}</div>
            {chips}
            <div class="actions">
                <button id="varios-agregar" class="primary" disabled=move || busy.get() || count() == 0 on:click=add>
                    {move || match count() {
                        0 => "Agregar a atajos".to_string(),
                        1 => "Agregar 1 a atajos".to_string(),
                        count => format!("Agregar {count} a atajos"),
                    }}
                </button>
                <button id="varios-cancelar" on:click=move |_| close.run(())>"Cancelar"</button>
                {move || {
                    let error = error.get();
                    (!error.is_empty()).then(|| v! { <p class="error" role="alert">{error}</p> })
                }}
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_piden_varias_por_renglon_o_con_punto_y_coma() {
        assert_eq!(split(" Juan 3:16,18 ;\n\nSalmos 23; "), ["Juan 3:16,18", "Salmos 23"]);
        assert!(split(" \n; ").is_empty());
    }
}
