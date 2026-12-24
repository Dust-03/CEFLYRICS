use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::FromRequestParts;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use ceflyrics_core::lan::{
    ASK_MS, DEFAULT_LAN_PORT, DataAction, DataAnswer, LanAddress, LanDataRequest, LanInfo, LanScreen, LanStatus,
    NetworkInterface, clean_media_detail, device_name, list_addresses, parse_port,
};
use ceflyrics_core::state::OnAirState;
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::io::ReaderStream;
use tokio_util::sync::CancellationToken;

use crate::LanHost;
use crate::control::{Control, DEVICES_KEY, Outgoing, PIN_KEY, PairError, Request as DataRequest, Sender, Session};

const PORT_KEY: &str = "lan.port";
const ENABLED_KEY: &str = "lan.enabled";
const LAST_IP_KEY: &str = "lan.lastIp";
const SOUND_KEY: &str = "lan.sound";

const RETRY: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_secs(5);
const AUTH: Duration = Duration::from_secs(5);
const ASK: Duration = Duration::from_millis(ASK_MS as u64);
const HEADERS: Duration = Duration::from_secs(60);
const SILENT_MS: i64 = 20_000;
const MAX_SCREENS: usize = 32;
const MAX_BODY: usize = 200;
const MAX_MESSAGE: usize = 65_536;
// El celular lo entiende como "te desvincularon".
const REJECTED: u16 = 4001;

// Sin módulos ni nada moderno: tiene que abrir en el navegador de un televisor viejo.
const PAGE: &str = include_str!("pantalla.html");

pub struct LanOptions {
    /// Carpeta con `pantalla.js` y `pantalla.css`, que arma vite.lan.config.ts.
    pub screen_folder: PathBuf,
    /// Página del control, y la carpeta de lo que pide por `/assets/`.
    pub control_page: PathBuf,
    pub assets_folder: PathBuf,
    pub apk: PathBuf,
    /// Donde se arma lo que sube o baja un celular.
    pub temp_folder: PathBuf,
    /// Para las pruebas: un puerto fijo, sin mirar el guardado.
    pub port: Option<u16>,
    /// El puerto que los navegadores usan si no se pone ninguno: con él, en la tele alcanza con la IP.
    pub plain_port: Option<u16>,
}

struct Client {
    screen: LanScreen,
    seen_at: i64,
}

struct Screen {
    client: Client,
    sender: Sender,
    kill: CancellationToken,
}

struct State {
    status: LanStatus,
    port: u16,
    plain_on: bool,
    addresses: Vec<LanAddress>,
    last_ip: Option<String>,
    sound: bool,
    screens: HashMap<u64, Screen>,
    // Las teles sin WebSocket, que preguntan por HTTP.
    polled: HashMap<String, Client>,
    control: Control,
    next_id: u64,
    // Cancelarlo corta todo lo que esté conectado.
    token: CancellationToken,
}

struct Inner {
    options: LanOptions,
    host: Arc<dyn LanHost>,
    runtime: Handle,
    state: Mutex<State>,
    // Lo que está escuchando. Con esto tomado nadie más prende, apaga ni cambia de puerto.
    listeners: tokio::sync::Mutex<Vec<JoinHandle<()>>>,
}

#[derive(Clone)]
pub struct LanServer(Arc<Inner>);

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as i64)
}

// La tele y el celular piden por http: el protocolo cef-media solo existe adentro del programa.
fn to_lan(message: &Value) -> String {
    message.to_string().replace("cef-media://media/", "/media/")
}

fn from_lan(value: &Value) -> Value {
    let text = value.to_string().replace("\"/media/", "\"cef-media://media/");
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

fn state_message(state: &OnAirState) -> String {
    to_lan(&json!({ "t": "state", "state": state }))
}

fn sound_message(on: bool) -> String {
    json!({ "t": "sound", "on": on }).to_string()
}

fn header_text(headers: &HeaderMap, name: impl header::AsHeaderName) -> &str {
    headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or("")
}

// Una página de internet abierta en la red no puede hablarle al control.
fn is_same_origin(headers: &HeaderMap) -> bool {
    let origin = header_text(headers, header::ORIGIN);
    origin.is_empty() || origin.strip_prefix("http://") == Some(header_text(headers, header::HOST))
}

fn query<'a>(uri: &'a Uri, name: &str) -> Option<&'a str> {
    uri.query()?
        .split('&')
        .find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name).map(|(_, value)| value))
}

// Desde el celular solo entran fotos y videos, con un nombre que Windows acepte.
fn upload_name(header: &str) -> Option<String> {
    let name = percent_encoding::percent_decode_str(header).decode_utf8().ok()?.replace('\\', "/");
    let name: Vec<char> =
        name.rsplit('/').next()?.chars().map(|ch| if ch < ' ' || "<>:\"|?*".contains(ch) { '_' } else { ch }).collect();
    let name: String = name[name.len().saturating_sub(120)..].iter().collect();
    let ext = Path::new(&name).extension()?.to_str()?.to_lowercase();
    ceflyrics_core::media::MEDIA_EXTENSIONS.contains(&ext.as_str()).then_some(name)
}

fn network_addresses() -> Vec<LanAddress> {
    use network_interface::{NetworkInterface as Adapter, NetworkInterfaceConfig};
    let adapters: Vec<(String, Vec<NetworkInterface>)> = Adapter::show()
        .unwrap_or_default()
        .into_iter()
        .map(|adapter| {
            let mac = adapter.mac_addr.clone().unwrap_or_default().to_lowercase();
            let entries = adapter
                .addr
                .iter()
                .map(|addr| addr.ip())
                .map(|ip| NetworkInterface {
                    address: ip.to_string(),
                    family: if ip.is_ipv4() { "IPv4" } else { "IPv6" }.into(),
                    internal: ip.is_loopback(),
                    mac: mac.clone(),
                })
                .collect();
            (adapter.name, entries)
        })
        .collect();
    list_addresses(&adapters)
}

fn asset_type(name: &str) -> Option<&'static str> {
    Some(match Path::new(name).extension()?.to_str()? {
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        _ => return None,
    })
}

fn empty(status: StatusCode) -> Response {
    (status, ()).into_response()
}

// Lo que se rechaza antes de leerlo entero: la conexión no puede seguir usándose.
fn refuse(status: StatusCode) -> Response {
    (status, [(header::CONNECTION, "close")]).into_response()
}

fn page(content_type: &'static str, body: impl Into<Body>) -> Response {
    ([(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, "no-cache")], body.into()).into_response()
}

fn json_response(status: StatusCode, value: &impl serde::Serialize) -> Response {
    let text = serde_json::to_string(value).unwrap_or_default();
    (status, [(header::CONTENT_TYPE, "application/json")], text).into_response()
}

async fn page_file(file: PathBuf, content_type: &'static str) -> Response {
    match tokio::fs::read(file).await {
        Ok(data) => page(content_type, data),
        Err(_) => empty(StatusCode::NOT_FOUND),
    }
}

async fn download(file: &Path, content_type: &'static str, name: &str) -> io::Result<Response> {
    let file = tokio::fs::File::open(file).await?;
    let size = file.metadata().await?.len();
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")).map_err(io::Error::other)?;
    let mut response = Body::from_stream(ReaderStream::new(file)).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CONTENT_LENGTH, size.into());
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    Ok(response)
}

async fn save_body(body: Body, file: &Path) -> io::Result<()> {
    let mut output = tokio::fs::File::create(file).await?;
    let mut chunks = body.into_data_stream();
    while let Some(chunk) = chunks.next().await {
        output.write_all(&chunk.map_err(io::Error::other)?).await?;
    }
    output.flush().await
}

impl LanServer {
    pub fn new(options: LanOptions, host: Arc<dyn LanHost>, runtime: Handle) -> Self {
        let control = Control::new(host.read_setting(PIN_KEY), host.read_setting(DEVICES_KEY));
        host.write_setting(PIN_KEY, json!(control.pin));
        // Una vez elegido, el puerto no cambia solo: si está ocupado se espera a que se libere.
        let port =
            options.port.or_else(|| parse_port(host.read_setting(PORT_KEY).as_ref())).unwrap_or(DEFAULT_LAN_PORT);
        let state = State {
            status: LanStatus::Off,
            port,
            plain_on: false,
            addresses: network_addresses(),
            last_ip: host.read_setting(LAST_IP_KEY).and_then(|ip| ip.as_str().map(String::from)),
            sound: host.read_setting(SOUND_KEY) == Some(Value::Bool(true)),
            screens: HashMap::new(),
            polled: HashMap::new(),
            control,
            next_id: 1,
            token: CancellationToken::new(),
        };
        Self(Arc::new(Inner { options, host, runtime, state: Mutex::new(state), listeners: Default::default() }))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap()
    }

    pub fn info(&self) -> LanInfo {
        let state = self.lock();
        let moved = |ip: &String| !state.addresses.is_empty() && !state.addresses.iter().any(|entry| entry.ip == *ip);
        let mut screens: Vec<LanScreen> = state
            .screens
            .values()
            .map(|screen| screen.client.screen.clone())
            .chain(state.polled.values().map(|client| client.screen.clone()))
            .collect();
        screens.sort_by_key(|screen| screen.id);
        LanInfo {
            status: state.status,
            port: state.port,
            public_port: self.0.options.plain_port.filter(|_| state.plain_on).unwrap_or(state.port),
            addresses: state.addresses.clone(),
            previous_ip: state.last_ip.clone().filter(moved),
            screens,
            sound: state.sound,
            pin: state.control.pin.clone(),
            devices: state.control.list(),
            apk: self.0.options.apk.is_file(),
        }
    }

    fn notify(&self) {
        self.0.host.on_change(self.info());
    }

    pub fn start(&self) {
        let server = self.clone();
        self.0.runtime.spawn(async move {
            if server.0.host.read_setting(ENABLED_KEY) != Some(Value::Bool(false)) {
                server.listen(&mut *server.0.listeners.lock().await);
            } else {
                server.notify();
            }
            loop {
                tokio::time::sleep(TICK).await;
                server.tick();
            }
        });
    }

    /// Al cerrar el programa: corta todo sin esperar.
    pub fn stop(&self) {
        self.lock().token.cancel();
    }

    pub async fn set_port(&self, port: u16) {
        let mut listeners = self.0.listeners.lock().await;
        if port == self.lock().port {
            return;
        }
        self.0.host.write_setting(PORT_KEY, json!(port));
        let was_off = {
            let mut state = self.lock();
            state.port = port;
            state.status == LanStatus::Off
        };
        if was_off {
            self.notify();
            return;
        }
        self.close(&mut listeners).await;
        self.listen(&mut listeners);
    }

    pub async fn set_enabled(&self, enabled: bool) {
        let mut listeners = self.0.listeners.lock().await;
        self.0.host.write_setting(ENABLED_KEY, json!(enabled));
        self.close(&mut listeners).await;
        if enabled {
            self.listen(&mut listeners);
        } else {
            self.notify();
        }
    }

    pub fn set_sound(&self, sound: bool) {
        self.0.host.write_setting(SOUND_KEY, json!(sound));
        {
            let mut state = self.lock();
            state.sound = sound;
            for screen in state.screens.values() {
                let _ = screen.sender.send(Outgoing::Text(sound_message(sound)));
            }
        }
        self.notify();
    }

    // Los celulares ya vinculados siguen entrando: el PIN solo sirve para vincular uno nuevo.
    pub fn renew_pin(&self) {
        let pin = crate::control::new_pin();
        self.0.host.write_setting(PIN_KEY, json!(pin));
        self.lock().control.pin = pin;
        self.notify();
    }

    pub fn unlink(&self, id: i64) {
        let requests = {
            let mut state = self.lock();
            // Se saca ya: mientras termina de cerrarse, la conexión todavía puede mandar.
            state.control.sessions.retain(|_, session| {
                if session.device_id == id {
                    let _ = session.sender.send(Outgoing::Close(REJECTED));
                }
                session.device_id != id
            });
            state.control.unlink(id)
        };
        for id in requests {
            self.close_request(id);
        }
        self.save_devices();
        self.notify();
    }

    // Cierra el cartel de un pedido que ya no vale.
    fn close_request(&self, id: i64) {
        self.0.host.ask_permission(LanDataRequest { id, device: None, action: None, media: None, cancelled: true });
    }

    pub fn set_always(&self, id: i64, value: bool) {
        match self.lock().control.devices.iter_mut().find(|device| device.id == id) {
            Some(device) => device.always_allow_data = value,
            None => return,
        }
        self.save_devices();
        self.notify();
    }

    fn save_devices(&self) {
        let devices = json!(self.lock().control.devices);
        self.0.host.write_setting(DEVICES_KEY, devices);
    }

    pub fn answer(&self, id: i64, answer: DataAnswer) {
        let Some(request) = self.lock().control.requests.remove(&id) else {
            return;
        };
        if answer == DataAnswer::Always {
            self.set_always(request.device_id, true);
        }
        let _ = request.answer.send(answer != DataAnswer::Deny);
    }

    pub fn broadcast(&self, on_air: &OnAirState) {
        let message = state_message(on_air);
        let state = self.lock();
        let senders = state.screens.values().map(|screen| &screen.sender);
        for sender in senders.chain(state.control.sessions.values().map(|session| &session.sender)) {
            let _ = sender.send(Outgoing::Text(message.clone()));
        }
    }

    /// Avisa que cambió una lista ("shortcuts", "timers", "media", "themes", "songs", "keys"), para que los
    /// celulares la vuelvan a pedir.
    pub fn notify_list(&self, list: &str) {
        let message = json!({ "t": list }).to_string();
        for session in self.lock().control.sessions.values() {
            let _ = session.sender.send(Outgoing::Text(message.clone()));
        }
    }

    fn listen(&self, listeners: &mut Vec<JoinHandle<()>>) {
        let token = CancellationToken::new();
        self.lock().token = token.clone();
        listeners.push(tokio::spawn(self.clone().run(token)));
    }

    async fn close(&self, listeners: &mut Vec<JoinHandle<()>>) {
        {
            let mut state = self.lock();
            state.token.cancel();
            state.status = LanStatus::Off;
            state.plain_on = false;
            state.screens.clear();
            state.polled.clear();
            state.control.sessions.clear();
        }
        for listener in listeners.drain(..) {
            let _ = listener.await;
        }
    }

    async fn run(self, token: CancellationToken) {
        loop {
            let port = self.lock().port;
            if let Ok(listener) = TcpListener::bind(("0.0.0.0", port)).await {
                self.set_status(LanStatus::On, &token);
                tokio::join!(self.accept(listener, &token), self.run_plain(&token));
                return;
            }
            self.set_status(LanStatus::Busy, &token);
            tokio::select! {
                () = tokio::time::sleep(RETRY) => {}
                () = token.cancelled() => return,
            }
        }
    }

    fn set_status(&self, status: LanStatus, token: &CancellationToken) {
        {
            let mut state = self.lock();
            if token.is_cancelled() || state.status == status {
                return;
            }
            state.status = status;
        }
        self.notify();
    }

    // Si el 80 lo tiene otro programa (Holyrics también lo usa) no es un error: queda la dirección con
    // puerto, y se vuelve a probar cada tanto.
    async fn run_plain(&self, token: &CancellationToken) {
        let Some(port) = self.0.options.plain_port else {
            return;
        };
        loop {
            if let Ok(listener) = TcpListener::bind(("0.0.0.0", port)).await {
                self.lock().plain_on = !token.is_cancelled();
                self.notify();
                self.accept(listener, token).await;
                return;
            }
            tokio::select! {
                () = tokio::time::sleep(TICK) => {}
                () = token.cancelled() => return,
            }
        }
    }

    async fn accept(&self, listener: TcpListener, token: &CancellationToken) {
        // Al salir se sueltan todas las conexiones juntas.
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                () = token.cancelled() => return,
                Some(_) = connections.join_next() => {}
                accepted = listener.accept() => match accepted {
                    Ok((stream, address)) => {
                        let _ = stream.set_nodelay(true);
                        connections.spawn(self.clone().serve(stream, address));
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                },
            }
        }
    }

    async fn serve(self, stream: tokio::net::TcpStream, address: SocketAddr) {
        let service = hyper::service::service_fn(move |request: Request<hyper::body::Incoming>| {
            let server = self.clone();
            async move { Ok::<_, std::convert::Infallible>(server.handle(request.map(Body::new), address).await) }
        });
        let mut builder = auto::Builder::new(TokioExecutor::new()).http1_only();
        // Con mayúsculas, como las manda todo el mundo: hay teles que no entienden otra cosa.
        builder.http1().title_case_headers(true).timer(TokioTimer::new()).header_read_timeout(HEADERS);
        let _ = builder.serve_connection_with_upgrades(TokioIo::new(stream), service).await;
    }

    fn tick(&self) {
        let addresses = network_addresses();
        let changed = {
            let mut state = self.lock();
            // Una tele que se apaga de golpe no avisa: deja de hablar.
            let limit = now_ms() - SILENT_MS;
            state
                .screens
                .values()
                .filter(|screen| screen.client.seen_at < limit)
                .for_each(|screen| screen.kill.cancel());
            let before = state.polled.len();
            state.polled.retain(|_, client| client.seen_at >= limit);
            let moved = state.addresses != addresses;
            state.addresses = addresses;
            moved || state.polled.len() != before
        };
        if changed {
            self.notify();
        }
    }

    fn new_client(&self, state: &mut State, ip: String, headers: &HeaderMap) -> Client {
        // La IP que escribieron en la tele es la que hay que seguir ofreciendo.
        let host = header_text(headers, header::HOST);
        let host = host.rsplit_once(':').map_or(host, |(host, _)| host);
        if state.last_ip.as_deref() != Some(host) && state.addresses.iter().any(|address| address.ip == host) {
            state.last_ip = Some(host.to_string());
            self.0.host.write_setting(LAST_IP_KEY, json!(host));
        }
        let id = state.next_id;
        state.next_id += 1;
        let device = device_name(header_text(headers, header::USER_AGENT)).to_string();
        Client { screen: LanScreen { id: id as i64, ip, device, width: 0, height: 0 }, seen_at: now_ms() }
    }

    async fn handle(&self, request: Request<Body>, address: SocketAddr) -> Response {
        let ip = address.ip().to_string();
        let path = request.uri().path().to_string();
        let get = matches!(*request.method(), Method::GET | Method::HEAD);
        if request.method() == Method::POST {
            return match path.as_str() {
                "/api/vincular" => self.pair(request, &ip).await,
                "/api/medios" => self.upload(request).await,
                "/api/datos/importar" => self.import_data(request).await,
                _ => empty(StatusCode::METHOD_NOT_ALLOWED),
            };
        }
        if !get {
            return empty(StatusCode::METHOD_NOT_ALLOWED);
        }
        match path.as_str() {
            "/" => page("text/html; charset=utf-8", PAGE),
            "/pantalla.js" | "/pantalla.css" => {
                let name = &path[1..];
                page_file(self.0.options.screen_folder.join(name), asset_type(name).unwrap_or_default()).await
            }
            "/ws" | "/control-ws" => self.upgrade(request, ip, path == "/ws").await,
            "/api/pantalla" => self.poll(&request, ip),
            // Con esto la app del celular reconoce a la PC en la red.
            "/api/ceflyrics" => json_response(StatusCode::OK, &json!({ "app": "ceflyrics" })),
            "/control" => (StatusCode::FOUND, [(header::LOCATION, "/control/")]).into_response(),
            "/control/" => page_file(self.0.options.control_page.clone(), "text/html; charset=utf-8").await,
            "/api/datos/exportar" => self.export_data(&request.uri().clone()).await,
            "/app.apk" => {
                let kind = "application/vnd.android.package-archive";
                let file = download(&self.0.options.apk, kind, "ceflyrics-control.apk").await;
                file.unwrap_or_else(|_| empty(StatusCode::NOT_FOUND))
            }
            _ => {
                if let Some(name) = path.strip_prefix("/media/") {
                    return self.send_media(name.to_string(), request.headers()).await;
                }
                // Un solo nombre de archivo, sin carpetas: desde la red no se llega a nada más.
                let asset = path
                    .strip_prefix("/assets/")
                    .filter(|name| name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte)));
                match asset.and_then(|name| Some((name, asset_type(name)?))) {
                    Some((name, kind)) => page_file(self.0.options.assets_folder.join(name), kind).await,
                    None => empty(StatusCode::NOT_FOUND),
                }
            }
        }
    }

    // Lo mismo que se manda por WebSocket, para la tele que no lo tiene.
    fn poll(&self, request: &Request<Body>, ip: String) -> Response {
        let number = |name: &str| query(request.uri(), name).and_then(|value| value.parse::<f64>().ok()).unwrap_or(0.0);
        let (width, height) = (number("w").round() as i64, number("h").round() as i64);
        let key = format!("{ip} {}", header_text(request.headers(), header::USER_AGENT));
        let (sound, changed) = {
            let mut state = self.lock();
            let known = state.polled.contains_key(&key);
            if !known {
                if state.screens.len() + state.polled.len() >= MAX_SCREENS {
                    return empty(StatusCode::SERVICE_UNAVAILABLE);
                }
                let client = self.new_client(&mut state, ip, request.headers());
                state.polled.insert(key.clone(), client);
            }
            let sound = state.sound;
            let client = state.polled.get_mut(&key).expect("recién agregada");
            client.seen_at = now_ms();
            let resized = (client.screen.width, client.screen.height) != (width, height);
            (client.screen.width, client.screen.height) = (width, height);
            (sound, !known || resized)
        };
        if changed {
            self.notify();
        }
        let on_air = state_message(&self.0.host.state());
        let pong = json!({ "t": "pong", "c": number("t"), "s": now_ms() });
        let headers = [(header::CONTENT_TYPE, "application/json; charset=utf-8"), (header::CACHE_CONTROL, "no-store")];
        (headers, format!("[{},{on_air},{pong}]", sound_message(sound))).into_response()
    }

    async fn upgrade(&self, request: Request<Body>, ip: String, screen: bool) -> Response {
        let (mut parts, _) = request.into_parts();
        if !screen && !is_same_origin(&parts.headers) {
            return empty(StatusCode::UNAUTHORIZED);
        }
        let Ok(upgrade) = WebSocketUpgrade::from_request_parts(&mut parts, &()).await else {
            return empty(StatusCode::NOT_FOUND);
        };
        let server = self.clone();
        upgrade.max_message_size(MAX_MESSAGE).max_frame_size(MAX_MESSAGE).on_upgrade(move |socket| async move {
            if screen {
                server.run_screen(socket, ip, parts.headers).await;
            } else {
                server.run_control(socket, ip).await;
            }
        })
    }

    async fn run_screen(self, socket: WebSocket, ip: String, headers: HeaderMap) {
        let (sender, outgoing) = mpsc::unbounded_channel();
        let (key, kill) = {
            let mut state = self.lock();
            if state.screens.len() + state.polled.len() >= MAX_SCREENS {
                return;
            }
            let client = self.new_client(&mut state, ip, &headers);
            let key = client.screen.id as u64;
            let kill = state.token.child_token();
            // Primero el sonido: el video que esté al aire tiene que arrancar ya como corresponde.
            let _ = sender.send(Outgoing::Text(sound_message(state.sound)));
            // Con el estado tomado: lo que cambie ahora se manda después de esto, no antes.
            let _ = sender.send(Outgoing::Text(state_message(&self.0.host.state())));
            state.screens.insert(key, Screen { client, sender: sender.clone(), kill: kill.clone() });
            (key, kill)
        };
        self.notify();
        let server = &self;
        let reply = &sender;
        pump(socket, outgoing, &kill, |text| Box::pin(async move { server.receive_from_screen(key, reply, &text) }))
            .await;
        if self.lock().screens.remove(&key).is_some() {
            self.notify();
        }
    }

    fn receive_from_screen(&self, key: u64, sender: &Sender, text: &str) {
        let message: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let resized = {
            let mut state = self.lock();
            let Some(screen) = state.screens.get_mut(&key) else {
                return;
            };
            screen.client.seen_at = now_ms();
            let number = |name: &str| message.get(name).and_then(Value::as_f64);
            match (message.get("t").and_then(Value::as_str), number("w"), number("h")) {
                (Some("ping"), ..) if number("c").is_some() => {
                    let pong = json!({ "t": "pong", "c": message["c"], "s": now_ms() });
                    let _ = sender.send(Outgoing::Text(pong.to_string()));
                    false
                }
                (Some("size"), Some(width), Some(height)) => {
                    screen.client.screen.width = width.round() as i64;
                    screen.client.screen.height = height.round() as i64;
                    true
                }
                _ => false,
            }
        };
        if resized {
            self.notify();
        }
    }

    async fn run_control(self, mut socket: WebSocket, ip: String) {
        // La primera palabra tiene que ser la llave, y rápido.
        let first = tokio::time::timeout(AUTH, async {
            while let Some(Ok(message)) = socket.recv().await {
                if let Message::Text(text) = message {
                    return serde_json::from_str::<Value>(&text).ok();
                }
            }
            None
        });
        let Ok(Some(message)) = first.await else {
            return;
        };
        let (sender, outgoing) = mpsc::unbounded_channel();
        let entered = {
            let mut state = self.lock();
            let token = message.get("token").and_then(Value::as_str).filter(|_| message["t"] == "auth");
            token.and_then(|token| state.control.device_with_token(token)).map(|device_id| {
                let key = state.next_id;
                state.next_id += 1;
                let _ = sender.send(Outgoing::Text(state_message(&self.0.host.state())));
                state.control.sessions.insert(key, Session { device_id, ip, sender: sender.clone() });
                (key, state.token.child_token())
            })
        };
        let Some((key, kill)) = entered else {
            let frame = CloseFrame { code: REJECTED, reason: "".into() };
            let _ = socket.send(Message::Close(Some(frame))).await;
            // Hasta que conteste: cortar antes puede perder el código, y el celular insistiría para siempre.
            let _ = tokio::time::timeout(AUTH, async { while let Some(Ok(_)) = socket.recv().await {} }).await;
            return;
        };
        self.notify();
        let server = &self;
        let reply = &sender;
        pump(socket, outgoing, &kill, |text| {
            let message: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            Box::pin(server.receive_from_phone(key, reply, message))
        })
        .await;
        if self.lock().control.sessions.remove(&key).is_some() {
            self.notify();
        }
    }

    async fn receive_from_phone(&self, key: u64, sender: &Sender, mut message: Value) {
        // Recién desvinculado, la conexión puede seguir abierta un instante.
        let Some(device_id) = self.lock().control.sessions.get(&key).map(|session| session.device_id) else {
            return;
        };
        let reply = |sender: &Sender, value: Value| {
            let _ = sender.send(Outgoing::Text(to_lan(&value)));
        };
        match message.get("t").and_then(Value::as_str) {
            Some("ping") => {
                reply(sender, json!({ "t": "pong", "c": message["c"], "s": now_ms() }));
                return;
            }
            Some("forget") => {
                self.unlink(device_id);
                return;
            }
            Some("dispatch") => {
                self.0.host.dispatch(&from_lan(&message["a"]));
                return;
            }
            _ => {}
        }
        let Some(method) = message.get("m").and_then(Value::as_str).map(String::from) else {
            return;
        };
        let id = message["id"].take();
        let args = match message["a"].take() {
            Value::Array(args) => args,
            _ => Vec::new(),
        };
        let (server, sender) = (self.clone(), sender.clone());
        if method == "data.request" {
            // Espera a que alguien conteste en la PC: mientras tanto el celular se sigue usando.
            tokio::spawn(async move {
                let ticket = server.request_data(device_id, &sender, &args).await;
                let result = ticket.map_or(json!({ "denied": true }), |ticket| json!({ "ticket": ticket }));
                reply(&sender, json!({ "id": id, "r": result }));
            });
            return;
        }
        let slow = matches!(method.as_str(), "media.list" | "shortcuts.list");
        let work = async move {
            let host = server.0.host.clone();
            let answer = tokio::task::spawn_blocking(move || host.call(&method, &args)).await;
            match answer {
                Ok(None) => {}
                Ok(Some(Ok(result))) => reply(&sender, json!({ "id": id, "r": result })),
                Ok(Some(Err(_))) | Err(_) => reply(&sender, json!({ "id": id, "r": null })),
            }
        };
        // De a uno y en orden, menos las listas que pueden estar haciendo miniaturas.
        if slow {
            tokio::spawn(work);
        } else {
            work.await;
        }
    }

    // Exportar, importar todo o mandar medios lo autoriza alguien en la PC, salvo que haya elegido "permitir siempre".
    async fn request_data(&self, device_id: i64, sender: &Sender, args: &[Value]) -> Option<String> {
        let action: DataAction = serde_json::from_value(args.first()?.clone()).ok()?;
        let media = match action {
            DataAction::Media => Some(clean_media_detail(args.get(1))?),
            _ => None,
        };
        let (answer, answered) = oneshot::channel();
        let (id, name) = {
            let mut state = self.lock();
            let device = state.control.devices.iter().find(|device| device.id == device_id)?;
            if device.always_allow_data {
                return Some(state.control.issue_ticket(device_id, action, media, now_ms()));
            }
            let name = device.name.clone();
            let id = state.control.next_request;
            state.control.next_request += 1;
            state.control.requests.insert(id, DataRequest { device_id, answer });
            (id, name)
        };
        self.0.host.ask_permission(LanDataRequest {
            id,
            device: Some(name),
            action: Some(action),
            media,
            cancelled: false,
        });
        let allowed = tokio::select! {
            answer = answered => answer.unwrap_or(false),
            // Si el celular se va o nadie contesta, el cartel de la PC se cierra solo.
            () = async { tokio::select! { () = sender.closed() => {}, () = tokio::time::sleep(ASK) => {} } } => {
                self.lock().control.requests.remove(&id);
                self.close_request(id);
                false
            }
        };
        allowed.then(|| self.lock().control.issue_ticket(device_id, action, media, now_ms()))
    }

    async fn pair(&self, request: Request<Body>, ip: &str) -> Response {
        let Ok(body) = axum::body::to_bytes(request.into_body(), MAX_BODY).await else {
            return refuse(StatusCode::PAYLOAD_TOO_LARGE);
        };
        // Sin datos válidos cuenta como un PIN equivocado.
        let input: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let field = |name: &str| input.get(name).cloned().unwrap_or(Value::Null);
        let result = self.lock().control.pair(ip, &field("pin"), &field("name"), now_ms());
        let (status, error) = match result {
            Ok(token) => {
                self.save_devices();
                self.notify();
                return json_response(StatusCode::OK, &json!({ "token": token }));
            }
            Err(PairError::Locked) => (StatusCode::TOO_MANY_REQUESTS, "locked"),
            Err(PairError::Name) => (StatusCode::BAD_REQUEST, "name"),
            Err(PairError::Pin) => (StatusCode::FORBIDDEN, "pin"),
        };
        json_response(status, &json!({ "error": error }))
    }

    fn use_ticket(&self, ticket: &str, action: DataAction) -> bool {
        self.lock().control.use_ticket(ticket, action, now_ms())
    }

    fn may_send(&self, headers: &HeaderMap, action: DataAction) -> bool {
        is_same_origin(headers) && self.use_ticket(header_text(headers, HeaderName::from_static("x-ticket")), action)
    }

    fn temp(&self, prefix: &str) -> io::Result<tempfile::TempDir> {
        tempfile::Builder::new().prefix(prefix).tempdir_in(&self.0.options.temp_folder)
    }

    async fn upload(&self, request: Request<Body>) -> Response {
        // Primero el nombre: un archivo rechazado no gasta el permiso que dio la PC.
        let Some(name) = upload_name(header_text(request.headers(), HeaderName::from_static("x-file-name"))) else {
            return refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE);
        };
        if !self.may_send(request.headers(), DataAction::Media) {
            return refuse(StatusCode::FORBIDDEN);
        }
        let save = async {
            let folder = self.temp("subida-").map_err(|error| error.to_string())?;
            let file = folder.path().join(name);
            save_body(request.into_body(), &file).await.map_err(|error| error.to_string())?;
            let host = self.0.host.clone();
            // La carpeta viaja con el trabajo: si el celular corta, se borra recién cuando nadie la usa.
            let work = tokio::task::spawn_blocking(move || {
                let _folder = folder;
                host.add_media(&file)
            });
            work.await.map_err(|error| error.to_string())?
        };
        match save.await {
            Ok(result) => json_response(StatusCode::OK, &result),
            Err(error) => {
                eprintln!("No se pudo guardar lo que mandó un celular: {error}");
                refuse(StatusCode::INTERNAL_SERVER_ERROR)
            }
        }
    }

    // El boleto lo da la PC al autorizar, sirve una sola vez y no es la llave del celular.
    async fn export_data(&self, uri: &Uri) -> Response {
        if !self.use_ticket(query(uri, "ticket").unwrap_or(""), DataAction::Export) {
            return empty(StatusCode::FORBIDDEN);
        }
        let Ok(folder) = self.temp("cef-exportar-") else {
            return empty(StatusCode::INTERNAL_SERVER_ERROR);
        };
        let file = folder.path().join("datos.ceflyrics");
        let (host, target) = (self.0.host.clone(), file.clone());
        let done = tokio::task::spawn_blocking(move || host.export_data(&target)).await;
        let Ok(Ok(counts)) = done else {
            return empty(StatusCode::INTERNAL_SERVER_ERROR);
        };
        // El celular solo recibe el archivo: el nombre avisa que la copia no está entera.
        let partial = if counts.missing.is_empty() { "" } else { "-incompleta" };
        let name = format!("CEFLYRICS-datos-{}{partial}.ceflyrics", chrono::Local::now().format("%Y-%m-%d"));
        match download(&file, "application/octet-stream", &name).await {
            // La carpeta se borra cuando termina la descarga, no antes.
            Ok(response) => response.map(|body| {
                Body::from_stream(body.into_data_stream().map(move |chunk| {
                    let _ = &folder;
                    chunk
                }))
            }),
            Err(_) => empty(StatusCode::INTERNAL_SERVER_ERROR),
        }
    }

    async fn import_data(&self, request: Request<Body>) -> Response {
        if !self.may_send(request.headers(), DataAction::Import) {
            return refuse(StatusCode::FORBIDDEN);
        }
        let load = async {
            let folder = self.temp("cef-importar-").map_err(|error| error.to_string())?;
            let file = folder.path().join("datos.ceflyrics");
            save_body(request.into_body(), &file).await.map_err(|error| error.to_string())?;
            let host = self.0.host.clone();
            let work = tokio::task::spawn_blocking(move || {
                let _folder = folder;
                host.import_data(&file)
            });
            work.await.map_err(|error| error.to_string())?
        };
        match load.await {
            Ok(counts) => json_response(StatusCode::OK, &counts),
            Err(error) => json_response(StatusCode::BAD_REQUEST, &json!({ "error": error })),
        }
    }

    async fn send_media(&self, name: String, headers: &HeaderMap) -> Response {
        let host = self.0.host.clone();
        let Ok(Some(path)) = tokio::task::spawn_blocking(move || host.media_file(&name)).await else {
            return empty(StatusCode::NOT_FOUND);
        };
        let range = header_text(headers, header::RANGE).to_string();
        match media_response(&path, Some(range.as_str()).filter(|range| !range.is_empty())).await {
            Ok(response) => response,
            Err(_) => empty(StatusCode::NOT_FOUND),
        }
    }
}

// Con Range, para que el video pueda saltar.
async fn media_response(path: &Path, range: Option<&str>) -> io::Result<Response> {
    let mut file = tokio::fs::File::open(path).await?;
    let size = file.metadata().await?.len();
    // Una copia vieja puede tener un archivo vacío: no hay rango que leer.
    if size == 0 {
        return Err(io::ErrorKind::NotFound.into());
    }
    let Some((start, length, partial)) = ceflyrics_core::media::parse_range(range, size) else {
        return Ok(empty(StatusCode::RANGE_NOT_SATISFIABLE));
    };
    file.seek(io::SeekFrom::Start(start)).await?;
    let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    let mut response = Body::from_stream(ReaderStream::with_capacity(file.take(length), 64 * 1024)).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(ceflyrics_core::media::mime_for_extension(ext)));
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CONTENT_LENGTH, length.into());
    if partial {
        let value = format!("bytes {start}-{}/{size}", start + length - 1);
        headers.insert(header::CONTENT_RANGE, HeaderValue::from_str(&value).map_err(io::Error::other)?);
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    Ok(response)
}

// Manda lo que haya para esta conexión y lee lo que llega, hasta que se corte o la corten.
async fn pump<'a>(
    socket: WebSocket,
    mut outgoing: mpsc::UnboundedReceiver<Outgoing>,
    kill: &CancellationToken,
    receive: impl Fn(String) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>,
) {
    let (mut sink, mut stream) = socket.split();
    loop {
        tokio::select! {
            () = kill.cancelled() => return,
            message = outgoing.recv() => {
                let (message, last) = match message {
                    Some(Outgoing::Text(text)) => (Message::Text(text.into()), false),
                    Some(Outgoing::Close(code)) => (Message::Close(Some(CloseFrame { code, reason: "".into() })), true),
                    None => return,
                };
                // Una tele apagada de golpe no recibe más: sin esto el envío quedaría esperando.
                let sent = tokio::select! {
                    sent = sink.send(message) => sent.is_ok(),
                    () = kill.cancelled() => false,
                };
                if !sent {
                    return;
                }
                if last {
                    let _ = tokio::time::timeout(AUTH, async { while let Some(Ok(_)) = stream.next().await {} }).await;
                    return;
                }
            }
            message = stream.next() => match message {
                Some(Ok(Message::Text(text))) => receive(text.to_string()).await,
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
        }
    }
}
