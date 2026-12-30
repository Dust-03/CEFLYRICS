use ceflyrics_core::api::{BibleInfo, DataCounts, ImportResult, RejectedImport};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::auto_backup::AutoBackupSection;
use super::song_search::{SongFinder, start};
use super::{Console, REMOVE_FAILED, SearchState};
use crate::bridge::{self, call};

macro_rules! v { ($($t:tt)*) => { view! { class = "s-datos", $($t)* } }; }

/// Lo que cuenta el panel: si está ocupado, cómo salió y qué no entró.
#[derive(Clone, Copy)]
pub struct Report {
    pub busy: RwSignal<bool>,
    pub message: RwSignal<String>,
    pub rejected: RwSignal<Vec<RejectedImport>>,
}

impl Report {
    pub fn clear(self) {
        self.message.set(String::new());
        self.rejected.set(Vec::new());
    }
}

fn summary(counts: &DataCounts) -> String {
    let DataCounts { songs, media, themes, timers, shortcuts, bibles, .. } = counts;
    format!(
        "{songs} canciones, {media} medios, {themes} estilos, {timers} temporizadores, {shortcuts} atajos y {bibles} \
         biblias importadas"
    )
}

#[component]
pub fn TransferPanel() -> impl IntoView {
    let console = expect_context::<Console>();
    let bibles = RwSignal::new(Vec::<BibleInfo>::new());
    let bible_name = RwSignal::new(String::new());
    let bible_code = RwSignal::new(String::new());
    let accepted = RwSignal::new(false);
    let confirm_import = RwSignal::new(false);
    let confirm_remove = RwSignal::new(String::new());
    let report = Report {
        busy: RwSignal::new(false),
        message: RwSignal::new(String::new()),
        rejected: RwSignal::new(Vec::new()),
    };
    let Report { busy, message, rejected } = report;
    spawn_local(bridge::load(bibles, "bible.list", json!([])));

    let changed = move || {
        console.library_rev.update(|rev| *rev += 1);
        console.load_library();
        console.load_shortcuts();
    };
    let show_import = move |result: &ImportResult, what: &str| {
        let repeated = result.repeated.filter(|count| *count > 0);
        let repeated = repeated.map(|count| format!(" {count} ya estaban y no se cargaron.")).unwrap_or_default();
        message.set(format!("Entraron {} {what}.{repeated}", result.added));
        rejected.set(result.rejected.clone());
        changed();
    };
    let import_songs = move |_| {
        run(report, "data.import-songs", json!([]), move |result| show_import(&result, "canciones"));
    };
    let export_songs = move |_| {
        run(report, "data.export-songs", json!([]), move |count: i64| {
            message.set(format!(
                "Se guardaron {count} canciones. El TXT lleva título y letra; el autor no, y va en \"Exportar todo\"."
            ));
        });
    };
    let import_bible = move |_| {
        let input = json!([bible_code.get_untracked(), bible_name.get_untracked()]);
        run(report, "data.import-bible", input, move |result: ImportResult| {
            show_import(&result, "libros");
            if result.added > 0 {
                bible_name.set(String::new());
                bible_code.set(String::new());
                accepted.set(false);
                spawn_local(bridge::load(bibles, "bible.list", json!([])));
            }
        });
    };
    let remove_bible = move |code: String| {
        spawn_local(async move {
            rejected.set(Vec::new());
            let removed = call::<Value>("data.remove-bible", json!([code])).await.is_ok();
            message.set(if removed { "" } else { REMOVE_FAILED }.into());
            confirm_remove.set(String::new());
            bridge::load(bibles, "bible.list", json!([])).await;
            changed();
        });
    };
    let export_all = move |_| {
        run(report, "data.export", json!([]), move |counts: DataCounts| {
            let saved = format!("Se guardaron {}.", summary(&counts));
            if counts.missing.is_empty() {
                message.set(saved);
                return;
            }
            message
                .set(format!("{saved} Atención: la copia quedó incompleta, porque estos archivos faltan en esta PC."));
            let reason = "no entró en la copia";
            rejected
                .set(counts.missing.into_iter().map(|name| RejectedImport { name, reason: reason.into() }).collect());
        });
    };
    let import_all = move |_| {
        confirm_import.set(false);
        // La consola se vuelve a abrir para mostrar los datos nuevos.
        run(report, "data.import", json!([]), move |_: DataCounts| {
            let _ = window().location().reload();
        });
    };

    let result = move || {
        let text = message.get();
        (!text.is_empty()).then(|| {
            let list = rejected.get();
            let list = (!list.is_empty()).then(|| {
                let items = list
                    .into_iter()
                    .map(|item| v! { <li><b>{format!("{}:", item.name)}</b> " " {item.reason}</li> })
                    .collect_view();
                v! { <ul id="datos-rechazados">{items}</ul> }
            });
            v! {
                <div class="result" id="datos-mensaje">
                    <p>{text}</p>
                    {list}
                </div>
            }
        })
    };
    let can_import_bible = move || {
        accepted.get()
            && bible_name.with(|text| !text.trim().is_empty())
            && bible_code.with(|text| !text.trim().is_empty())
    };
    let imported = move || {
        let list: Vec<_> = bibles.get().into_iter().filter(|bible| bible.imported).collect();
        (!list.is_empty()).then(|| {
            let items = list
                .into_iter()
                .map(|BibleInfo { code, name, .. }| {
                    let code = StoredValue::new(code);
                    let actions = move || {
                        if confirm_remove.get() == code.get_value() {
                            v! {
                                <button class="live" on:click=move |_| remove_bible(code.get_value())>"Sí, borrar"</button>
                                <button on:click=move |_| confirm_remove.set(String::new())>"No"</button>
                            }
                            .into_any()
                        } else {
                            v! { <button data-borrar-biblia="" on:click=move |_| confirm_remove.set(code.get_value())>"Borrar"</button> }
                                .into_any()
                        }
                    };
                    v! { <li><span><b>{code.get_value()}</b> " " {name}</span> {actions}</li> }
                })
                .collect_view();
            v! { <ul id="biblias-importadas">{items}</ul> }
        })
    };
    let everything = move || {
        if confirm_import.get() {
            v! {
                <p class="warning" id="datos-confirmar">
                    "Esto reemplaza todo eso en esta PC. Las biblias de fábrica no se tocan."
                </p>
                <div class="actions">
                    <button id="datos-importar-si" class="live" on:click=import_all>"Elegir archivo y reemplazar"</button>
                    <button on:click=move |_| confirm_import.set(false)>"Cancelar"</button>
                </div>
            }
            .into_any()
        } else {
            v! {
                <div class="actions">
                    <button id="datos-exportar" disabled=busy on:click=export_all>"Exportar todo"</button>
                    <button id="datos-importar" disabled=busy on:click=move |_| confirm_import.set(true)>"Importar todo"</button>
                </div>
            }
            .into_any()
        }
    };

    v! {
        <div class="panel" id="transferir">
            {result}
            <section>
                <h3>"Canciones"</h3>
                <p>
                    "Importá archivos TXT, con una línea en blanco entre diapositivas, OpenLyrics (.xml) o el JSON que exporta Holyrics, con todas las canciones juntas. El nombre del TXT es el título."
                </p>
                <div class="actions">
                    <button
                        id="canciones-buscar"
                        class="primary"
                        disabled=move || busy.get() || matches!(console.song_search.get(), SearchState::Running(_))
                        on:click=move |_| start(console, report)
                    >
                        "Buscar en esta PC"
                    </button>
                    <button id="canciones-importar" disabled=busy on:click=import_songs>"Importar canciones"</button>
                    <button id="canciones-exportar" disabled=busy on:click=export_songs>"Exportar canciones"</button>
                </div>
                <SongFinder report=report imported=move |result| show_import(result, "canciones") />
            </section>

            <section>
                <h3>"Biblias"</h3>
                <p>
                    "Importá una versión en XML (.xml o .xmm), que trae la Biblia entera en un archivo, o en USFM, con un archivo por libro."
                </p>
                <div class="fields">
                    <input id="biblia-nombre" type="text" maxlength="60" placeholder="Nombre: Reina-Valera 1960" bind:value=bible_name />
                    <input id="biblia-sigla" type="text" maxlength="12" placeholder="Sigla: RVR1960" bind:value=bible_code />
                </div>
                <label class="legal">
                    <input id="biblia-acepto" type="checkbox" bind:checked=accepted />
                    " Tengo derecho a usar esta versión. Muchas traducciones tienen derechos de autor y cargarlas es mi responsabilidad."
                </label>
                <div class="actions">
                    <button
                        id="biblia-importar"
                        class="primary"
                        disabled=move || busy.get() || !can_import_bible()
                        on:click=import_bible
                    >
                        "Elegir archivos e importar"
                    </button>
                </div>
                {imported}
            </section>

            <section>
                <h3>"Todo"</h3>
                <p>
                    "Un solo archivo con canciones, medios, estilos, temporizadores, atajos, botones de salida y biblias importadas, para pasarlo a otra PC."
                </p>
                {everything}
            </section>

            <AutoBackupSection report=report />
        </div>
    }
}

/// Un pedido que abre un diálogo: si se cancela no pasa nada.
pub fn run<T: DeserializeOwned + 'static>(
    report: Report,
    method: &'static str,
    args: Value,
    done: impl FnOnce(T) + 'static,
) {
    let Report { busy, message, .. } = report;
    busy.set(true);
    report.clear();
    spawn_local(async move {
        let result = call::<Value>(method, args).await;
        busy.set(false);
        match result {
            Ok(value) if value.get("canceled").is_some() => {}
            Ok(value) => match serde_json::from_value(value) {
                Ok(value) => done(value),
                Err(error) => message.set(error.to_string()),
            },
            Err(error) => message.set(error),
        }
    });
}
