//! La copia que se hace sola, en Configuración, Importar y exportar.

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::{Value, json};

use super::Console;
use super::transfer::Report;
use crate::bridge::{call, send};

macro_rules! v { ($($t:tt)*) => { view! { class = "s-datos", $($t)* } }; }

#[component]
pub fn AutoBackupSection(report: Report) -> impl IntoView {
    let console = expect_context::<Console>();
    let status = move || {
        console.backup.get().map(|backup| {
            let waits = backup.on && backup.error.is_none();
            let last = match &backup.last {
                Some(last) => format!("Última copia: {last}."),
                None if waits => "Todavía no hay ninguna: la primera se hace sola en un rato.".into(),
                None => "No hay ninguna copia.".into(),
            };
            v! {
                <p id="copia-estado">{last} " Se guardan en " <b class="path">{backup.folder}</b></p>
                {backup.error.map(|error| v! { <p id="copia-error" class="warning" role="alert">{error}</p> })}
            }
        })
    };
    let is_on = move || console.backup.with(|backup| backup.as_ref().is_some_and(|backup| backup.on));
    let done = RwSignal::new(false);
    let ask = move |method: &'static str| {
        done.set(false);
        report.busy.set(true);
        spawn_local(async move {
            // Si falla, el motivo llega con el estado. Cancelar el diálogo no es un error.
            let answer = call::<Value>(method, json!([])).await;
            report.busy.set(false);
            done.set(answer.is_ok_and(|answer| answer.is_null()));
        });
    };
    v! {
        <section id="copia">
            <h3>"Copia automática"</h3>
            <label class="legal">
                <input
                    id="copia-automatica"
                    type="checkbox"
                    prop:checked=is_on
                    on:change:target=move |event| send("backup.set", json!([event.target().checked()]))
                />
                " Guardar todo una vez por semana, sin que tengas que acordarte. Quedan las últimas cuatro."
            </label>
            {status}
            <p>
                "Lo más seguro es un pendrive u otro disco: una copia en el mismo disco se pierde con él. Para recuperarla, usá Importar todo."
            </p>
            <div class="actions">
                <button id="copia-ahora" disabled=report.busy on:click=move |_| ask("backup.now")>"Hacer una ahora"</button>
                <button id="copia-carpeta" disabled=report.busy on:click=move |_| ask("backup.folder")>"Cambiar carpeta"</button>
                {move || done.get().then(|| v! { <span id="copia-hecha" role="status">"✓ Copia guardada"</span> })}
            </div>
        </section>
    }
}
