use std::time::Duration;

use ceflyrics_core::lan::{LanInfo, LanStatus, lan_address, parse_port};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::json;

use crate::bridge::{self, call, send};

macro_rules! v { ($($t:tt)*) => { view! { class = "s-lan", $($t)* } }; }

/// Un QR como imagen SVG, con un cuadro de margen.
fn qr_image(text: &str) -> String {
    let Ok(code) = qrcode::QrCode::new(text) else { return String::new() };
    let width = code.width();
    let dots: String = code
        .to_colors()
        .iter()
        .enumerate()
        .filter(|(_, color)| **color == qrcode::Color::Dark)
        .map(|(index, _)| format!("M{} {}h1v1h-1z", index % width + 1, index / width + 1))
        .collect();
    let size = width + 2;
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" width="280" height="280" shape-rendering="crispEdges"><path fill="#fff" d="M0 0h{size}v{size}H0z"/><path d="{dots}"/></svg>"##
    );
    format!("data:image/svg+xml,{}", String::from(js_sys::encode_uri_component(&svg)))
}

#[component]
pub fn TransmissionPanel() -> impl IntoView {
    let info = RwSignal::new(None::<LanInfo>);
    let port_text = RwSignal::new(String::new());
    let update = move |value: LanInfo| {
        // Cada pantalla que entra avisa: eso no tiene que borrar lo que se está escribiendo.
        if info.with_untracked(|info| info.as_ref().map(|info| info.port)) != Some(value.port) {
            port_text.set(value.port.to_string());
        }
        info.set(Some(value));
    };
    bridge::on("lan", update);
    spawn_local(async move {
        if let Ok(value) = call("lan.info", json!([])).await {
            update(value);
        }
    });

    // El formulario del puerto va afuera de lo que se redibuja con cada aviso, para no perder el foco.
    let ready = Memo::new(move |_| info.with(Option::is_some));
    move || {
        ready.get().then(|| {
            v! {
                <div class="panel" id="transmision">
                    {move || info.get().map(|info| view! { <Status info=info /> })}
                    <div class="columns">
                        <PortForm info=info port_text=port_text />
                        {move || {
                            info.get().and_then(|info| info.addresses.into_iter().next()).map(|main| v! {
                                <section>
                                    <h3>"Para que la IP tampoco cambie"</h3>
                                    <p class="note">
                                        {format!(
                                            "La IP la asigna el router y puede cambiar. En su configuración, buscá \"reserva de DHCP\" y reservá {} para esta dirección física: ",
                                            main.ip,
                                        )}
                                        <b id="lan-mac">{main.mac}</b>
                                    </p>
                                </section>
                            })
                        }}
                    </div>
                </div>
            }
        })
    }
}

#[component]
fn PortForm(info: RwSignal<Option<LanInfo>>, port_text: RwSignal<String>) -> impl IntoView {
    let new_port = Memo::new(move |_| parse_port(Some(&json!(port_text.get()))));
    let can_save = move || {
        new_port.get().is_some_and(|port| info.with(|info| info.as_ref().is_some_and(|info| info.port != port)))
    };
    let save = move |event: web_sys::SubmitEvent| {
        event.prevent_default();
        if let Some(port) = new_port.get_untracked() {
            send("lan.set-port", json!([port]));
        }
    };
    let note = move || {
        if new_port.get().is_none() && port_text.with(|text| !text.is_empty()) {
            "Tiene que ser un número entre 1024 y 65535."
        } else {
            "Es siempre este, todos los días. Cambialo solo si otro programa lo usa."
        }
    };
    v! {
        <section>
            <h3>"Puerto reservado"</h3>
            <form on:submit=save>
                <input id="lan-puerto" type="text" inputmode="numeric" aria-label="Puerto" bind:value=port_text />
                <button id="lan-puerto-guardar" disabled=move || !can_save()>"Guardar"</button>
            </form>
            <p class="note">{note}</p>
        </section>
    }
}

#[component]
fn Status(info: LanInfo) -> impl IntoView {
    let copied = RwSignal::new(false);
    let main = info.addresses.first();
    let is_off = info.status == LanStatus::Off;
    let address = main.map(|main| lan_address(&main.ip, info.public_port)).unwrap_or_default();
    // Anda aunque un antivirus o una VPN de esta PC filtre el 80. Un QR no se escribe: usa siempre esta.
    let port_address = main.map(|main| lan_address(&main.ip, info.port)).unwrap_or_default();
    let (class, state) = match info.status {
        LanStatus::On => ("pill on", "Transmitiendo"),
        LanStatus::Busy => ("pill busy", "Puerto ocupado"),
        LanStatus::Off => ("pill off", "Apagada"),
    };
    let copy = {
        let address = address.clone();
        move |_| {
            let written = window().navigator().clipboard().write_text(&address);
            spawn_local(async move {
                if wasm_bindgen_futures::JsFuture::from(written).await.is_ok() {
                    copied.set(true);
                    set_timeout(move || copied.set(false), Duration::from_millis(1500));
                }
            });
        }
    };

    let alerts = v! {
        {(info.status == LanStatus::Busy).then(|| v! {
            <p class="alert" id="lan-ocupado">
                {format!(
                    "Otro programa está usando el puerto {}. Se vuelve a probar solo cada 5 segundos; si sigue así, cerrá ese programa o elegí otro puerto abajo.",
                    info.port,
                )}
            </p>
        })}
        {info.previous_ip.as_ref().map(|ip| v! {
            <p class="alert" id="lan-cambio">
                {format!("La dirección de esta PC cambió: antes era {ip}. En la tele hay que escribir la nueva.")}
            </p>
        })}
    };

    let how_to = if main.is_none() {
        v! { <p class="alert" id="lan-sin-red">"Esta PC no está conectada a ninguna red. Conectala al router o al Wi-Fi."</p> }
            .into_any()
    } else if is_off {
        ().into_any()
    } else {
        let mut others = Vec::new();
        if port_address != address {
            others.push(port_address.clone());
        }
        others.extend(
            info.addresses[1..]
                .iter()
                .map(|other| format!("{} ({})", lan_address(&other.ip, info.public_port), other.adapter)),
        );
        let others = (!others.is_empty()).then(|| {
            let list = others
                .into_iter()
                .enumerate()
                .map(|(index, other)| v! { {if index > 0 { " o " } else { "" }} <b>{other}</b> })
                .collect_view();
            v! { <p class="note" id="lan-otras">"Si no conecta, probá con " {list} "."</p> }
        });
        let dots = if address.contains(':') { ", con los dos puntos" } else { "" };
        v! {
            <section class="hero">
                <div class="address">
                    <span class="label">"En el navegador de la tele escribí"</span>
                    <strong id="lan-direccion">{address}</strong>
                    <button id="lan-copiar" on:click=copy>{move || if copied.get() { "Copiada" } else { "Copiar" }}</button>
                </div>
                <figure>
                    <img id="lan-qr" src=qr_image(&format!("http://{port_address}")) alt=format!("Código QR de {port_address}") />
                    <figcaption>"O escaneá con el celular"</figcaption>
                </figure>
            </section>
            <ol>
                <li>"Conectá la tele al mismo router o Wi-Fi que esta PC."</li>
                <li>{format!("Abrí el navegador de la tele y escribí la dirección tal cual{dots}.")}</li>
                <li>"Apretá OK en el control para pantalla completa. La tele se adapta sola a su resolución."</li>
            </ol>
            {others}
            <p class="note">
                "Si Windows pregunta por el firewall, elegí Permitir en redes privadas. Sin eso la tele no llega a esta PC."
            </p>
        }
        .into_any()
    };

    let screens = if info.screens.is_empty() {
        v! { <p class="note">"Todavía no hay ninguna. Aparecen acá apenas abren la dirección."</p> }.into_any()
    } else {
        let list = info
            .screens
            .iter()
            .map(|screen| {
                let size =
                    (screen.width > 0).then(|| v! { <span>{format!("{} × {}", screen.width, screen.height)}</span> });
                v! { <li><b>{screen.device.clone()}</b> <span>{screen.ip.clone()}</span> {size}</li> }
            })
            .collect_view();
        v! { <ul id="lan-pantallas">{list}</ul> }.into_any()
    };

    let pairing = (main.is_some() && info.status == LanStatus::On).then(|| {
        let app = info.apk.then(|| v! {
            <figure>
                <img id="lan-qr-app" src=qr_image(&format!("http://{port_address}/app.apk")) alt="Código QR para bajar la app" />
                <figcaption>"Bajar el control para Android"</figcaption>
            </figure>
        });
        let control = qr_image(&format!("http://{port_address}/control/?pin={}", info.pin));
        v! {
            <section>
                <h3>"Control desde el celular"</h3>
                <div class="pairing">
                    {app}
                    <figure>
                        <img id="lan-qr-control" src=control alt="Código QR para abrir el control" />
                        <figcaption>"Abrir sin instalar"</figcaption>
                    </figure>
                    <div class="pin">
                        <span class="label">"PIN"</span>
                        <strong id="lan-pin">{info.pin.clone()}</strong>
                        <button id="lan-pin-cambiar" on:click=move |_| send("lan.renew-pin", json!([]))>"Cambiar PIN"</button>
                        <p class="note">
                            "La app encuentra esta PC sola y pide el PIN y un nombre una sola vez. El PIN sirve para vincular celulares nuevos."
                        </p>
                    </div>
                </div>
            </section>
        }
    });

    let devices = (!info.devices.is_empty()).then(|| {
        let list = info
            .devices
            .iter()
            .map(|device| {
                let id = device.id;
                let state = match &device.ip {
                    Some(ip) => format!("Conectado · {ip}"),
                    None => "Sin conexión".into(),
                };
                let always = device.always_allow_data;
                v! {
                    <li>
                        <b>{device.name.clone()}</b>
                        <span class:online=device.ip.is_some()>{state}</span>
                        {always.then(|| v! {
                            <em class="always" title="Exporta e importa todos los datos sin preguntar">"Permiso siempre"</em>
                        })}
                        <div class="device-actions">
                            {always.then(|| v! {
                                <button data-quitar-permiso=id.to_string() on:click=move |_| send("lan.revoke-always", json!([id]))>
                                    "Quitar permiso"
                                </button>
                            })}
                            <button on:click=move |_| send("lan.unlink", json!([id]))>"Desvincular"</button>
                        </div>
                    </li>
                }
            })
            .collect_view();
        v! {
            <section>
                <h3>{format!("Celulares vinculados ({})", info.devices.len())}</h3>
                <ul id="lan-celulares">{list}</ul>
            </section>
        }
    });

    v! {
        <header>
            <h2>"Transmisión"</h2>
            <span id="lan-estado" class=class>{state}</span>
            <button id="lan-encender" on:click=move |_| send("lan.set-enabled", json!([is_off]))>
                {if is_off { "Encender" } else { "Apagar" }}
            </button>
        </header>
        {alerts}
        {how_to}
        <section>
            <h3>{format!("Pantallas conectadas ({})", info.screens.len())}</h3>
            {screens}
        </section>
        {pairing}
        {devices}
        <section>
            <label class="sound">
                <input
                    id="lan-sonido"
                    type="checkbox"
                    prop:checked=info.sound
                    on:change:target=move |event| send("lan.set-sound", json!([event.target().checked()]))
                />
                " "
                <b>"Sonido en las teles"</b>
            </label>
            <p class="note">"Para una tele en otro ambiente. En la misma sala que los parlantes se escucha con eco."</p>
        </section>
    }
}
