//! La conexión del celular con la PC: el mismo WebSocket y los mismos mensajes de siempre.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use ceflyrics_core::lan::ASK_MS;
use ceflyrics_core::state::OnAirState;
use futures_channel::oneshot;
use gloo_timers::callback::{Interval, Timeout};
use leptos::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{CloseEvent, MessageEvent, RequestInit, Response, WebSocket};

const TOKEN_KEY: &str = "cef-control-token";
const RECONNECT_MS: u32 = 1500;
const PING_MS: u32 = 5000;
const SILENT_MS: f64 = 12_000.0;
// Lo que se espera una respuesta. Un pedido de permiso tarda lo que tarde alguien en contestarlo en la PC.
const CALL_MS: u32 = 15_000;
const REJECTED_CODE: u16 = 4001;

pub enum Event {
    State(Box<OnAirState>),
    Online(bool),
    Shortcuts,
    Timers,
    Media,
    Themes,
    Songs,
    Keys,
    /// Lo desvincularon desde la PC.
    Rejected,
}

pub enum PairResult {
    Ok(String),
    Error(&'static str),
}

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

pub fn saved_token() -> Option<String> {
    storage()?.get_item(TOKEN_KEY).ok()?
}

pub fn forget_token() {
    if let Some(storage) = storage() {
        let _ = storage.remove_item(TOKEN_KEY);
    }
}

/// Manda algo a la PC y devuelve el código y el JSON de la respuesta. None: no se llegó.
pub async fn post(url: &str, headers: &[(&str, &str)], body: &JsValue) -> Option<(u16, Value)> {
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_body(body);
    let list = web_sys::Headers::new().ok()?;
    for (name, value) in headers {
        list.set(name, value).ok()?;
    }
    init.set_headers(&list);
    let response: Response =
        JsFuture::from(window().fetch_with_str_and_init(url, &init)).await.ok()?.dyn_into().ok()?;
    let text = JsFuture::from(response.text().ok()?).await.ok()?.as_string().unwrap_or_default();
    Some((response.status(), serde_json::from_str(&text).unwrap_or(Value::Null)))
}

pub async fn pair(pin: &str, name: &str) -> PairResult {
    const OFFLINE: &str = "No se pudo llegar a la PC.";
    let body = json!({ "pin": pin, "name": name }).to_string();
    let Some((status, answer)) = post("/api/vincular", &[], &body.into()).await else {
        return PairResult::Error(OFFLINE);
    };
    match (status, answer["token"].as_str()) {
        (429, _) => PairResult::Error("Demasiados intentos. Esperá un minuto."),
        (400, _) => PairResult::Error("Escribí un nombre para reconocer este celular."),
        (200, Some(token)) => match storage().map(|storage| storage.set_item(TOKEN_KEY, token)) {
            Some(Ok(())) => PairResult::Ok(token.to_string()),
            _ => PairResult::Error(OFFLINE),
        },
        _ => PairResult::Error("El PIN no coincide. Miralo en Transmisión, en la PC."),
    }
}

thread_local! {
    // El reloj del celular puede estar corrido: los temporizadores usan el de la PC.
    static CLOCK_OFFSET: Cell<f64> = const { Cell::new(0.0) };
}

/// La hora de la PC.
pub fn now() -> f64 {
    js_sys::Date::now() + CLOCK_OFFSET.get()
}

type Handlers = (Closure<dyn FnMut()>, Closure<dyn FnMut(MessageEvent)>, Closure<dyn FnMut(CloseEvent)>);

struct Inner {
    token: String,
    listener: Box<dyn Fn(Event)>,
    socket: RefCell<Option<WebSocket>>,
    handlers: RefCell<Option<Handlers>>,
    heard_at: Cell<f64>,
    best_round_trip: Cell<f64>,
    next_id: Cell<u32>,
    pending: RefCell<HashMap<u32, oneshot::Sender<Value>>>,
    stopped: Cell<bool>,
    ticker: RefCell<Option<Interval>>,
}

impl Inner {
    fn send(&self, message: &Value) -> bool {
        let socket = self.socket.borrow();
        let open = socket.as_ref().filter(|socket| socket.ready_state() == WebSocket::OPEN);
        open.is_some_and(|socket| socket.send_with_str(&message.to_string()).is_ok())
    }

    fn ping(&self) {
        self.send(&json!({ "t": "ping", "c": js_sys::Date::now() }));
    }

    fn on_pong(&self, sent_at: f64, server_time: f64) {
        let received = js_sys::Date::now();
        let round_trip = received - sent_at;
        if round_trip > self.best_round_trip.get() + 20.0 {
            return;
        }
        self.best_round_trip.set(self.best_round_trip.get().min(round_trip));
        CLOCK_OFFSET.set(server_time - (sent_at + received) / 2.0);
    }

    fn on_message(&self, text: &str) {
        self.heard_at.set(js_sys::Date::now());
        let Ok(mut message) = serde_json::from_str::<Value>(text) else { return };
        match message["t"].as_str() {
            Some("state") => {
                if let Ok(state) = serde_json::from_value(message["state"].take()) {
                    (self.listener)(Event::Online(true));
                    (self.listener)(Event::State(Box::new(state)));
                }
            }
            Some("shortcuts") => (self.listener)(Event::Shortcuts),
            Some("timers") => (self.listener)(Event::Timers),
            Some("media") => (self.listener)(Event::Media),
            Some("themes") => (self.listener)(Event::Themes),
            Some("songs") => (self.listener)(Event::Songs),
            Some("keys") => (self.listener)(Event::Keys),
            Some("pong") => {
                if let (Some(sent_at), Some(server_time)) = (message["c"].as_f64(), message["s"].as_f64()) {
                    self.on_pong(sent_at, server_time);
                }
            }
            _ => {
                let id = message["id"].as_u64().and_then(|id| u32::try_from(id).ok());
                let waiting = id.and_then(|id| self.pending.borrow_mut().remove(&id));
                if let Some(waiting) = waiting {
                    let _ = waiting.send(message["r"].take());
                }
            }
        }
    }

    fn on_close(self: &Rc<Self>, code: u16) {
        // Al soltarlos, a quien esperaba una respuesta le llega que no hay conexión.
        self.pending.borrow_mut().clear();
        (self.listener)(Event::Online(false));
        if code == REJECTED_CODE {
            self.stopped.set(true);
            (self.listener)(Event::Rejected);
        } else if !self.stopped.get() {
            let this = self.clone();
            Timeout::new(RECONNECT_MS, move || this.open()).forget();
        }
    }

    fn open(self: &Rc<Self>) {
        if self.stopped.get() {
            return;
        }
        let host = window().location().host().unwrap_or_default();
        let Ok(socket) = WebSocket::new(&format!("ws://{host}/control-ws")) else { return };
        self.heard_at.set(js_sys::Date::now());
        let this = self.clone();
        let on_open = Closure::<dyn FnMut()>::new(move || {
            this.send(&json!({ "t": "auth", "token": this.token }));
            this.ping();
        });
        let this = self.clone();
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            this.on_message(&event.data().as_string().unwrap_or_default());
        });
        let this = self.clone();
        let on_close = Closure::<dyn FnMut(CloseEvent)>::new(move |event: CloseEvent| this.on_close(event.code()));
        socket.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        socket.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        *self.socket.borrow_mut() = Some(socket);
        *self.handlers.borrow_mut() = Some((on_open, on_message, on_close));
    }
}

#[derive(Clone, Copy)]
pub struct Connection(StoredValue<Rc<Inner>, LocalStorage>);

impl Connection {
    pub fn new(token: String, listener: impl Fn(Event) + 'static) -> Self {
        let inner = Rc::new(Inner {
            token,
            listener: Box::new(listener),
            socket: RefCell::default(),
            handlers: RefCell::default(),
            heard_at: Cell::new(0.0),
            best_round_trip: Cell::new(f64::INFINITY),
            next_id: Cell::new(1),
            pending: RefCell::default(),
            stopped: Cell::new(false),
            ticker: RefCell::default(),
        });
        let this = inner.clone();
        *inner.ticker.borrow_mut() = Some(Interval::new(PING_MS, move || {
            let open = this.socket.borrow().clone().filter(|socket| socket.ready_state() == WebSocket::OPEN);
            if let Some(socket) = open {
                this.ping();
                if js_sys::Date::now() - this.heard_at.get() > SILENT_MS {
                    let _ = socket.close();
                }
            }
        }));
        inner.open();
        Self(StoredValue::new_local(inner))
    }

    fn inner(self) -> Option<Rc<Inner>> {
        self.0.try_get_value()
    }

    /// None: sin conexión, o la PC no pudo o no respondió.
    pub async fn call<T: DeserializeOwned>(self, method: &str, args: Value) -> Option<T> {
        let answer = {
            let inner = self.inner()?;
            let id = inner.next_id.replace(inner.next_id.get() + 1);
            let (sender, answer) = oneshot::channel();
            inner.pending.borrow_mut().insert(id, sender);
            if !inner.send(&json!({ "id": id, "m": method, "a": args })) {
                inner.pending.borrow_mut().remove(&id);
                return None;
            }
            let wait = if method == "data.request" { ASK_MS + 10_000 } else { CALL_MS };
            // Al sacarlo, a quien esperaba le llega que no hubo respuesta. Si ya la tuvo, no hay nada que sacar.
            Timeout::new(wait, move || drop(inner.pending.borrow_mut().remove(&id))).forget();
            answer
        };
        serde_json::from_value(answer.await.ok()?).ok()
    }

    pub fn dispatch(self, action: &impl Serialize) {
        if let Some(inner) = self.inner() {
            inner.send(&json!({ "t": "dispatch", "a": action }));
        }
    }

    /// Se va este celular: la PC lo saca de la lista.
    pub fn forget(self) {
        if let Some(inner) = self.inner() {
            inner.send(&json!({ "t": "forget" }));
        }
    }

    pub fn stop(self) {
        let Some(inner) = self.inner() else { return };
        inner.stopped.set(true);
        inner.ticker.borrow_mut().take();
        if let Some(socket) = inner.socket.borrow_mut().take() {
            socket.set_onopen(None);
            socket.set_onmessage(None);
            socket.set_onclose(None);
            let _ = socket.close();
        }
    }
}
