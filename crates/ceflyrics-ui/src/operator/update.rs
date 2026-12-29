//! El aviso de que hay una versión nueva: qué trae, la descarga y cuándo instalarla.

use ceflyrics_core::api::{AppInfo, Update, UpdateStage};
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

use crate::bridge;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-version", $($t)* } }; }

#[component]
pub fn UpdateNotice(info: RwSignal<Option<AppInfo>>) -> impl IntoView {
    let update = RwSignal::new(None::<Update>);
    // Mientras se descarga se puede seguir trabajando: el aviso vuelve cuando está lista.
    let hidden = RwSignal::new(false);
    bridge::on("update", move |next: Option<Update>| update.set(next));
    spawn_local(bridge::load(update, "update.get", json!([])));

    let version = Memo::new(move |_| update.with(|update| update.as_ref().map(|update| update.version.clone())));
    let stage = Memo::new(move |_| update.with(|update| update.as_ref().map(|update| update.stage)));
    let is_loading = Memo::new(move |_| matches!(stage.get(), Some(UpdateStage::Downloading(_))));
    let percent = move || match stage.get() {
        Some(UpdateStage::Downloading(percent)) => percent.floor(),
        _ => 0.0,
    };
    let is_open = Memo::new(move |_| version.with(Option::is_some) && !(is_loading.get() && hidden.get()));
    // El foco queda en la opción que no cambia nada: un Enter sin mirar no cierra el programa.
    let later = NodeRef::<html::Button>::new();
    // Sin el porcentaje: con cada uno se volverían a armar los botones.
    let step = Memo::new(move |_| {
        stage.get().map(|stage| match stage {
            UpdateStage::Downloading(_) => UpdateStage::Downloading(0.0),
            other => other,
        })
    });
    Effect::new(move |_| {
        step.track();
        if let Some(button) = later.get() {
            let _ = button.focus();
        }
    });
    let dismiss = move |_| bridge::send("update.dismiss", json!([]));
    let download = move |_| {
        hidden.set(false);
        bridge::send("update.download", json!([]));
    };
    let notes = move || {
        let notes =
            update.with_untracked(|update| update.as_ref().map(|update| update.notes.clone()).unwrap_or_default());
        (!notes.is_empty()).then(|| {
            let list = notes.into_iter().map(|note| v! { <li>{note}</li> }).collect_view();
            v! {
                <h3>"Qué trae"</h3>
                <ul class="notes" tabindex="0">{list}</ul>
            }
        })
    };
    let body = move || {
        match step.get()? {
        UpdateStage::Offered => Some(
            v! {
                <p>"Mientras se descarga podés seguir usando el programa."</p>
                <div class="actions">
                    <button id="actualizacion-luego" data-cerrar="" node_ref=later on:click=dismiss>"Más tarde"</button>
                    <button id="actualizacion-descargar" class="primary" on:click=download>"Descargar"</button>
                </div>
            }
            .into_any(),
        ),
        UpdateStage::Downloading(_) => Some(
            v! {
                <p>{move || format!("Descargando… {} %", percent())}</p>
                <div class="bar" role="progressbar" aria-label="Descarga" aria-valuemin="0" aria-valuemax="100" aria-valuenow=move || percent().to_string()>
                    <span style:width=move || format!("{}%", percent())></span>
                </div>
                <div class="actions">
                    <button id="actualizacion-seguir" data-cerrar="" node_ref=later on:click=move |_| hidden.set(true)>
                        "Seguir usando el programa"
                    </button>
                </div>
            }
            .into_any(),
        ),
        UpdateStage::Ready => Some(
            v! {
                <p>"Ya está descargada. Si la instalás ahora, el programa se cierra, se actualiza solo y vuelve a abrirse. Windows te va a pedir permiso."</p>
                <div class="actions">
                    <button id="actualizacion-al-cerrar" data-cerrar="" node_ref=later on:click=dismiss>"Instalar al cerrar"</button>
                    <button id="actualizacion-instalar" class="primary" on:click=move |_| bridge::send("update.install", json!([]))>
                        "Reiniciar e instalar"
                    </button>
                </div>
            }
            .into_any(),
        ),
        UpdateStage::Failed => Some(
            v! {
                <p role="alert">"No se pudo descargar. Revisá que haya internet y probá de nuevo."</p>
                <div class="actions">
                    <button id="actualizacion-luego" data-cerrar="" node_ref=later on:click=dismiss>"Más tarde"</button>
                    <button id="actualizacion-descargar" class="primary" on:click=download>"Reintentar"</button>
                </div>
            }
            .into_any(),
        ),
    }
    };

    move || {
        is_open.get().then(|| {
            v! {
                <div class="backdrop">
                    <div id="actualizacion" class="update" role="dialog" aria-modal="true" aria-labelledby="actualizacion-titulo">
                        <header>
                            <h2 id="actualizacion-titulo">"Hay una versión nueva"</h2>
                            <p class="versions">
                                <span>{move || info.get().map(|info| info.version)}</span>
                                <span aria-label="pasa a">"→"</span>
                                <strong>{move || version.get()}</strong>
                            </p>
                        </header>
                        {notes}
                        {body}
                    </div>
                </div>
            }
        })
    }
}
