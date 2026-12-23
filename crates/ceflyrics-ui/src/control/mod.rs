//! El control desde el celular: primero se vincula con el PIN y después maneja la salida.

mod connection;
mod data;
mod remote;
mod timers;

use connection::{Connection, PairResult, forget_token, pair, saved_token};
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::{JsCast, JsValue};

use crate::splash::Splash;
use remote::Remote;

macro_rules! v { ($($t:tt)*) => { view! { class = "s-vincular", $($t)* } }; }

/// La app de Android deja acá sus funciones; en el navegador no está.
fn native_app() -> Option<JsValue> {
    js_sys::Reflect::get(&window(), &"CefApp".into()).ok().filter(|app| !app.is_falsy())
}

fn choose_another_pc() {
    let Some(app) = native_app() else { return };
    if let Ok(reset) =
        js_sys::Reflect::get(&app, &"reset".into()).and_then(|reset| reset.dyn_into::<js_sys::Function>())
    {
        let _ = reset.call0(&app);
    }
}

fn pin_from_link() -> String {
    let search = window().location().search().unwrap_or_default();
    let mut parts = search.trim_start_matches('?').split('&');
    parts.find_map(|part| part.strip_prefix("pin=")).unwrap_or("").to_string()
}

#[component]
pub fn App() -> impl IntoView {
    let token = RwSignal::new(saved_token());
    let link_pin = pin_from_link();
    // Sale de la pantalla el PIN que vino en el enlace, para que no quede en el historial.
    if !link_pin.is_empty() && token.with_untracked(Option::is_none) {
        let path = window().location().pathname().unwrap_or_default();
        let _ = window().history().and_then(|history| history.replace_state_with_url(&JsValue::NULL, "", Some(&path)));
    }
    let pin = RwSignal::new(link_pin);
    let name = RwSignal::new(String::new());
    let error = RwSignal::new("");
    let busy = RwSignal::new(false);

    let submit = move |event: web_sys::SubmitEvent| {
        event.prevent_default();
        busy.set(true);
        error.set("");
        spawn_local(async move {
            let result = pair(pin.get_untracked().trim(), &name.get_untracked()).await;
            busy.set(false);
            match result {
                PairResult::Ok(value) => token.set(Some(value)),
                PairResult::Error(message) => error.set(message),
            }
        });
    };
    let leave = move |connection: Connection, rejected: bool| {
        if rejected {
            error.set("Este celular fue desvinculado desde la PC. Volvé a vincularlo.");
        } else {
            connection.forget();
        }
        connection.stop();
        forget_token();
        pin.set(String::new());
        token.set(None);
    };

    view! {
        <Splash />
        {move || match token.get() {
            Some(token) => view! { <Remote token=token on_leave=leave /> }.into_any(),
            None => v! {
                <form class="pair" on:submit=submit>
                    <h1>"Control de CEFLYRICS"</h1>
                    <p>"Se hace una sola vez. El PIN aparece en la PC, en el menú Transmisión."</p>
                    <input
                        id="control-nombre"
                        class="name"
                        maxlength="30"
                        autocomplete="off"
                        placeholder="Nombre de este celular"
                        aria-label="Nombre de este celular"
                        bind:value=name
                    />
                    <input
                        id="control-pin"
                        inputmode="numeric"
                        autocomplete="off"
                        maxlength="6"
                        placeholder="000000"
                        aria-label="PIN"
                        bind:value=pin
                    />
                    <button
                        id="control-vincular"
                        class="primary"
                        disabled=move || {
                            busy.get() || pin.with(|pin| pin.trim().chars().count() != 6) || name.with(|name| name.trim().is_empty())
                        }
                    >
                        "Vincular"
                    </button>
                    {move || {
                        let error = error.get();
                        (!error.is_empty()).then(|| v! { <p id="control-error" class="error">{error}</p> })
                    }}
                    {native_app().map(|_| v! {
                        <button type="button" on:click=move |_| choose_another_pc()>"Elegir otra PC"</button>
                    })}
                </form>
            }
                .into_any(),
        }}
    }
}
