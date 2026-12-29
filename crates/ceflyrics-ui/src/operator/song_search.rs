//! Traer canciones que ya están en esta PC: archivos sueltos en los discos, o Holyrics abierto.

use ceflyrics_core::api::{FoundSongs, ImportResult, SongFileKind, SongSearch};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

use super::transfer::{Report, run};
use super::{Console, SearchState};
use crate::bridge::call;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-datos", $($t)* } }; }

fn kind_name(kind: SongFileKind) -> &'static str {
    match kind {
        SongFileKind::Holyrics => "Exportadas de Holyrics",
        SongFileKind::OpenLyrics => "OpenLyrics",
        SongFileKind::Text => "Archivos TXT",
    }
}

fn songs(count: i64) -> String {
    if count == 1 { "1 canción".into() } else { format!("{count} canciones") }
}

/// Empieza la búsqueda. Sigue aunque se cambie de menú.
pub fn start(console: Console, report: Report) {
    if matches!(console.song_search.get_untracked(), SearchState::Running(_)) {
        return;
    }
    report.clear();
    console.song_search.set(SearchState::Running(0));
    spawn_local(async move {
        match call::<SongSearch>("data.search-songs", json!([])).await {
            Ok(result) => console.song_search.set(SearchState::Done(result)),
            Err(error) => {
                console.song_search.set(SearchState::Idle);
                report.message.set(error);
            }
        }
    });
}

#[component]
pub fn SongFinder(report: Report, imported: impl Fn(&ImportResult) + Copy + Send + 'static) -> impl IntoView {
    let console = expect_context::<Console>();
    // Lo que trae canciones nuevas. Los TXT van sin marcar: pueden ser cualquier cosa.
    let fresh = Memo::new(move |_| {
        console.song_search.with(|state| match state {
            SearchState::Done(result) => result.found.iter().filter(|item| item.new > 0).cloned().collect(),
            _ => Vec::<FoundSongs>::new(),
        })
    });
    let chosen = RwSignal::new(Vec::<bool>::new());
    Effect::new(move |_| {
        chosen.set(fresh.with(|list| list.iter().map(|item| item.kind != SongFileKind::Text).collect()));
    });
    let picked = move || {
        let chosen = chosen.get();
        let mut list = fresh.get();
        let mut index = 0;
        list.retain(|_| {
            index += 1;
            chosen.get(index - 1) == Some(&true)
        });
        list
    };
    let load = move |_| {
        let files: Vec<String> = untrack(picked).into_iter().flat_map(|item| item.files).collect();
        run(report, "data.import-found", json!([files]), move |result: ImportResult| {
            console.song_search.set(SearchState::Idle);
            imported(&result);
        });
    };

    let port = RwSignal::new("8091".to_string());
    let token = RwSignal::new(String::new());
    let from_holyrics = move |_| {
        run(report, "data.import-holyrics", json!([port.get_untracked(), token.get_untracked()]), move |result| {
            token.set(String::new());
            imported(&result);
        });
    };

    let rows = move || {
        fresh
            .get()
            .into_iter()
            .enumerate()
            .map(|(index, item)| {
                let repeated = (item.repeated > 0).then(|| format!(", y {} que ya tenés", item.repeated));
                v! {
                    <li>
                        <label class="found">
                            <input
                                type="checkbox"
                                prop:checked=move || chosen.with(|chosen| chosen.get(index) == Some(&true))
                                on:change:target=move |event| {
                                    let on = event.target().checked();
                                    chosen.update(|chosen| if let Some(slot) = chosen.get_mut(index) { *slot = on });
                                }
                            />
                            <span>
                                <b>{songs(item.new)} {repeated}</b>
                                <small>{kind_name(item.kind)}</small>
                                <small class="path">{item.folder}</small>
                            </span>
                        </label>
                    </li>
                }
            })
            .collect_view()
    };
    let state = move || {
        match console.song_search.get() {
        SearchState::Idle => ().into_any(),
        SearchState::Running(folders) => v! {
            <p id="canciones-buscando" class="searching" role="status">
                {format!("Buscando en los discos… {folders} carpetas. Puede tardar hasta dos minutos; mientras tanto podés seguir usando el programa.")}
            </p>
        }
        .into_any(),
        SearchState::Done(result) => {
            let has_new = fresh.with(|list| !list.is_empty());
            let known: i64 = result.found.iter().filter(|item| item.new == 0).map(|item| item.repeated).sum();
            let summary = match (has_new, known) {
                (true, _) => "Elegí qué cargar. Las que ya tenés no se repiten.".to_string(),
                (false, 0) => "No encontramos archivos de canciones en esta PC.".to_string(),
                (false, _) => "Todas las canciones que hay en archivos ya están cargadas.".to_string(),
            };
            v! {
                <div class="search" id="canciones-encontradas">
                    <p>{summary}</p>
                    {(!result.complete).then(|| v! { <p>"Se acabó el tiempo antes de mirar todas las carpetas. Lo que falte se puede cargar con Importar canciones."</p> })}
                    {has_new.then(|| v! {
                        <ul>{rows}</ul>
                        <div class="actions">
                            <button
                                id="canciones-cargar"
                                class="primary"
                                disabled=move || report.busy.get() || picked().is_empty()
                                on:click=load
                            >
                                {move || format!("Cargar {}", songs(picked().iter().map(|item| item.new).sum()))}
                            </button>
                            <button on:click=move |_| console.song_search.set(SearchState::Idle)>"Cancelar"</button>
                        </div>
                    })}
                </div>
            }
            .into_any()
        }
    }
    };
    let has_holyrics = Memo::new(move |_| {
        console.song_search.with(|state| matches!(state, SearchState::Done(result) if result.holyrics))
    });

    v! {
        {state}
        <details id="holyrics" open=has_holyrics>
            <summary>
                {move || if has_holyrics.get() {
                    "Holyrics está en esta PC: traer todas sus canciones"
                } else {
                    "Traer todas las canciones de Holyrics"
                }}
            </summary>
            <p>"Holyrics guarda sus canciones adentro del programa, no en archivos sueltos. Con Holyrics abierto en esta PC se las podemos pedir todas juntas:"</p>
            <ol>
                <li>"En Holyrics, abrí Archivo, Configuración, API Server, y prendelo."</li>
                <li>"En administrar permisos, creá una clave (token) con permiso para GetSongs y GetSong."</li>
                <li>"Copiala acá. No se guarda ni sale de esta PC."</li>
            </ol>
            <div class="fields">
                <input id="holyrics-clave" type="text" maxlength="200" autocomplete="off" placeholder="Clave (token)" aria-label="Clave de Holyrics" bind:value=token />
                <input id="holyrics-puerto" type="text" inputmode="numeric" maxlength="5" aria-label="Puerto de Holyrics" title="Puerto" bind:value=port />
            </div>
            <div class="actions">
                <button
                    id="holyrics-traer"
                    class="primary"
                    disabled=move || report.busy.get() || token.with(|token| token.trim().is_empty())
                    on:click=from_holyrics
                >
                    "Traer canciones"
                </button>
            </div>
        </details>
    }
}
