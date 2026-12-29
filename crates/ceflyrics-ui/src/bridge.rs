//! Los pedidos de la consola al programa.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use ceflyrics_core::state::Action;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["__TAURI__", "core"], js_name = invoke, catch)]
    async fn invoke(command: &str, args: JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["__TAURI__", "event"], js_name = listen)]
    fn listen(event: &str, handler: &js_sys::Function) -> js_sys::Promise;
}

fn to_js(value: &impl Serialize) -> JsValue {
    js_sys::JSON::parse(&serde_json::to_string(value).unwrap_or_default()).unwrap_or(JsValue::NULL)
}

pub fn from_js<T: DeserializeOwned>(value: &JsValue) -> Option<T> {
    let text: String = js_sys::JSON::stringify(value).ok()?.into();
    serde_json::from_str(&text).ok()
}

pub async fn call<T: DeserializeOwned>(method: &str, args: Value) -> Result<T, String> {
    let args = to_js(&serde_json::json!({ "method": method, "args": args }));
    let answer = invoke("call", args).await.map_err(|error| error.as_string().unwrap_or_default())?;
    serde_json::from_str(&answer.as_string().unwrap_or_default()).map_err(|error| error.to_string())
}

/// Un pedido del que no importa la respuesta. Se cumplen en orden, también si se cierra enseguida.
pub fn send(method: &'static str, args: Value) {
    let args = to_js(&serde_json::json!({ "method": method, "args": args }));
    spawn_local(async move { drop(invoke("send", args).await) });
}

pub fn dispatch(action: &Action) {
    let args = to_js(&serde_json::json!({ "action": action }));
    spawn_local(async move { drop(invoke("dispatch", args).await) });
}

pub fn window_action(action: &'static str) {
    let args = to_js(&serde_json::json!({ "action": action }));
    spawn_local(async move { drop(invoke("window_action", args).await) });
}

/// Escucha un aviso del programa mientras la consola esté abierta.
pub fn on<T: DeserializeOwned + 'static>(event: &str, handler: impl Fn(T) + 'static) {
    let closure = Closure::<dyn Fn(JsValue)>::new(move |event: JsValue| {
        let payload = js_sys::Reflect::get(&event, &"payload".into()).unwrap_or(JsValue::NULL);
        if let Some(value) = from_js(&payload) {
            handler(value);
        }
    });
    let _ = listen(event, closure.as_ref().unchecked_ref());
    closure.forget();
}

thread_local! {
    static ASKED: RefCell<HashMap<u64, u32>> = RefCell::default();
}

// El turno de un pedido nuevo para esa señal: los anteriores ya no valen.
fn next_turn<T: 'static>(signal: RwSignal<T>) -> (u64, u32) {
    let mut hasher = DefaultHasher::new();
    signal.hash(&mut hasher);
    let key = hasher.finish();
    let turn = ASKED.with_borrow_mut(|asked| {
        let turn = asked.entry(key).or_default();
        *turn += 1;
        *turn
    });
    (key, turn)
}

/// Cambia la señal ya, sin esperar al programa, y descarta la respuesta vieja que venga en camino.
pub fn set_now<T: Send + Sync + 'static>(signal: RwSignal<T>, value: T) {
    next_turn(signal);
    signal.set(value);
}

/// Pide una lista y la deja en la señal; si falla, queda la que estaba.
/// Las respuestas pueden llegar cruzadas: vale la del último pedido.
pub async fn load<T: DeserializeOwned + Send + Sync + 'static>(signal: RwSignal<T>, method: &str, args: Value) {
    let (key, turn) = next_turn(signal);
    let answer = call(method, args).await;
    if ASKED.with_borrow(|asked| asked.get(&key) != Some(&turn)) {
        return;
    }
    match answer {
        Ok(value) => signal.set(value),
        Err(error) => leptos::logging::error!("{method}: {error}"),
    }
}
