use ceflyrics_core::lan::{DataAction, DataAnswer, LanDataRequest, MediaDetail};
use leptos::html;
use leptos::prelude::*;
use serde_json::json;

use crate::bridge;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-pedido", $($t)* } }; }

fn media_summary(detail: &MediaDetail) -> String {
    let count = |number: i64, one: &str, many: &str| format!("{number} {}", if number == 1 { one } else { many });
    let mut parts = Vec::new();
    if detail.images > 0 {
        parts.push(count(detail.images, "foto", "fotos"));
    }
    if detail.videos > 0 {
        parts.push(count(detail.videos, "video", "videos"));
    }
    let bytes = detail.bytes as f64;
    let size = if bytes >= 1e9 {
        format!("{:.1} GB", bytes / 1e9).replace('.', ",")
    } else {
        format!("{} MB", (bytes / 1e6).round().max(1.0))
    };
    format!("{} ({size})", parts.join(" y "))
}

/// Los pedidos de los celulares esperan en fila: se contesta uno por vez.
#[component]
pub fn DataRequest() -> impl IntoView {
    let queue = RwSignal::new(Vec::<LanDataRequest>::new());
    bridge::on("data-request", move |request: LanDataRequest| {
        queue.update(|queue| {
            if request.cancelled {
                queue.retain(|item| item.id != request.id);
            } else {
                queue.push(request);
            }
        });
    });
    let current = Memo::new(move |_| queue.with(|queue| queue.first().cloned()));
    let answer = move |choice: DataAnswer| {
        if let Some(request) = current.get_untracked() {
            bridge::send("lan.answer", json!([request.id, choice]));
            queue.update(|queue| drop(queue.remove(0)));
        }
    };
    // Con cada pedido el foco queda en Denegar: un Enter sin mirar no entrega ni pisa nada.
    let deny = NodeRef::<html::Button>::new();
    Effect::new(move |_| {
        current.track();
        if let Some(button) = deny.get() {
            let _ = button.focus();
        }
    });

    move || {
        current.get().map(|request| {
            let device = request.device.unwrap_or_default();
            let action = request.action.unwrap_or(DataAction::Export);
            let title = match action {
                DataAction::Export => "exportar todos los datos",
                DataAction::Import => "importar todos los datos",
                DataAction::Media => "importar fotos y videos",
            };
            let detail = match (&request.media, action) {
                (Some(media), _) => format!(
                    "Envía {} a los medios de esta PC. Se suman a los que ya hay: no se borra nada.",
                    media_summary(media)
                )
                .into_any(),
                (None, DataAction::Import) => v! {
                    "Envía una copia que " <strong>"reemplaza"</strong>
                    " las canciones, medios, estilos, cuentas regresivas, atajos, botones de salida y biblias importadas de esta PC. Lo que hay ahora se pierde."
                }
                .into_any(),
                _ => "Se lleva una copia de las canciones, medios, estilos, cuentas regresivas, atajos, botones de salida y biblias importadas de esta PC. El PIN y los celulares vinculados no salen."
                    .into_any(),
            };
            let more = move || {
                let waiting = queue.with(Vec::len).saturating_sub(1);
                let plural = if waiting > 1 { "s" } else { "" };
                (waiting > 0).then(|| v! { <p class="more">{format!("{waiting} pedido{plural} más esperando")}</p> })
            };
            v! {
                <div class="backdrop">
                    <div
                        id="pedido-datos"
                        class="request"
                        class:import=action == DataAction::Import
                        role="alertdialog"
                        aria-modal="true"
                        aria-labelledby="pedido-titulo"
                        aria-describedby="pedido-detalle"
                    >
                        <p class="from">
                            <svg
                                viewBox="0 0 24 24"
                                width="18"
                                height="18"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="1.8"
                                aria-hidden="true"
                            >
                                <rect x="7" y="3" width="10" height="18" rx="2" />
                                <path d="M11 18h2" stroke-linecap="round" />
                            </svg>
                            " Pedido desde el celular"
                        </p>
                        <h2 id="pedido-titulo">{format!("{device} quiere {title}")}</h2>
                        <p id="pedido-detalle" class="detail">{detail}</p>
                        <div class="actions">
                            <button id="pedido-permitir" class="primary" on:click=move |_| answer(DataAnswer::Once)>
                                "Permitir"
                            </button>
                            <button id="pedido-siempre" on:click=move |_| answer(DataAnswer::Always)>
                                {format!("Permitir siempre de este dispositivo ({device})")}
                            </button>
                            <button id="pedido-denegar" class="deny" node_ref=deny on:click=move |_| answer(DataAnswer::Deny)>
                                "Denegar"
                            </button>
                        </div>
                        {more}
                    </div>
                </div>
            }
        })
    }
}
