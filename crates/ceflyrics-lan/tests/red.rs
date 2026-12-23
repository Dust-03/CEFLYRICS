//! El servidor de verdad, con un programa de mentira detrás: lo que piden las teles y los celulares.

use std::collections::HashMap;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ceflyrics_core::api::{DataCounts, MediaAddResult};
use ceflyrics_core::lan::{DataAnswer, LanDataRequest, LanInfo, LanStatus};
use ceflyrics_core::state::{OnAirState, parse_action, reduce};
use ceflyrics_lan::{LanHost, LanOptions, LanServer};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[derive(Default)]
struct Pc {
    state: Mutex<OnAirState>,
    settings: Mutex<HashMap<String, Value>>,
    server: Mutex<Option<LanServer>>,
    asked: Mutex<Vec<LanDataRequest>>,
    uploaded: Mutex<Vec<(String, String)>>,
    folder: PathBuf,
}

impl LanHost for Pc {
    fn state(&self) -> OnAirState {
        self.state.lock().unwrap().clone()
    }
    fn dispatch(&self, action: &Value) {
        let Some(action) = parse_action(action) else { return };
        let next = {
            let mut state = self.state.lock().unwrap();
            *state = reduce(&state, action);
            state.clone()
        };
        let server = self.server.lock().unwrap().clone();
        server.unwrap().broadcast(&next);
    }
    fn call(&self, method: &str, args: &[Value]) -> Option<Result<Value, String>> {
        match method {
            "eco" => Some(Ok(json!(args))),
            "falla" => Some(Err("no".into())),
            _ => None,
        }
    }
    fn read_setting(&self, key: &str) -> Option<Value> {
        self.settings.lock().unwrap().get(key).cloned()
    }
    fn write_setting(&self, key: &str, value: Value) {
        self.settings.lock().unwrap().insert(key.into(), value);
    }
    fn media_file(&self, name: &str) -> Option<PathBuf> {
        let file = self.folder.join(name);
        (name == format!("{HASH}.mp4") && file.is_file()).then_some(file)
    }
    fn add_media(&self, file: &Path) -> Result<MediaAddResult, String> {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        self.uploaded.lock().unwrap().push((name, std::fs::read_to_string(file).unwrap()));
        Ok(MediaAddResult { added: 1, rejected: vec![] })
    }
    fn export_data(&self, target: &Path) -> Result<DataCounts, String> {
        std::fs::write(target, "copia").unwrap();
        Ok(counts())
    }
    fn import_data(&self, source: &Path) -> Result<DataCounts, String> {
        if std::fs::read_to_string(source).unwrap() == "copia" {
            Ok(counts())
        } else {
            Err("El archivo no es una copia".into())
        }
    }
    fn on_change(&self, _info: LanInfo) {}
    fn ask_permission(&self, request: LanDataRequest) {
        self.asked.lock().unwrap().push(request);
    }
}

fn counts() -> DataCounts {
    DataCounts { songs: 1, media: 0, themes: 0, timers: 0, shortcuts: 0, bibles: 0 }
}

struct Setup {
    pc: Arc<Pc>,
    server: LanServer,
    base: String,
    ws: String,
    dir: tempfile::TempDir,
}

fn free_port() -> u16 {
    TcpListener::bind("0.0.0.0:0").unwrap().local_addr().unwrap().port()
}

async fn until(what: &str, check: impl Fn() -> bool) {
    for _ in 0..400 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no pasó: {what}");
}

async fn start(settings: Value, plain_port: Option<u16>) -> Setup {
    start_on(free_port(), settings, plain_port).await
}

async fn start_on(port: u16, settings: Value, plain_port: Option<u16>) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_path_buf();
    std::fs::write(folder.join(format!("{HASH}.mp4")), "0123456789").unwrap();
    std::fs::write(folder.join("index.html"), "control").unwrap();
    std::fs::write(folder.join("app-1.wasm"), "wasm").unwrap();
    std::fs::write(folder.join("secreto.db"), "no").unwrap();
    std::fs::write(folder.join("pantalla.js"), "js").unwrap();
    std::fs::create_dir(folder.join("tmp")).unwrap();
    let settings = settings.as_object().unwrap().clone().into_iter().collect();
    let pc = Arc::new(Pc { settings: Mutex::new(settings), folder: folder.clone(), ..Default::default() });
    let options = LanOptions {
        screen_folder: folder.clone(),
        control_page: folder.join("index.html"),
        assets_folder: folder.clone(),
        apk: folder.join("falta.apk"),
        temp_folder: folder.join("tmp"),
        port: Some(port),
        plain_port,
    };
    let server = LanServer::new(options, pc.clone(), tokio::runtime::Handle::current());
    *pc.server.lock().unwrap() = Some(server.clone());
    server.start();
    Setup { pc, server, base: format!("http://127.0.0.1:{port}"), ws: format!("ws://127.0.0.1:{port}"), dir }
}

async fn start_on_air() -> Setup {
    let setup = start(json!({ "lan.pin": "123456" }), None).await;
    let server = setup.server.clone();
    until("transmitir", || server.info().status == LanStatus::On).await;
    setup
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn next(socket: &mut Socket) -> Value {
    let wait = async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Text(text))) => return serde_json::from_str(&text).unwrap(),
                Some(Ok(Message::Close(frame))) => return json!({ "close": frame.map(|f| u16::from(f.code)) }),
                Some(Ok(_)) => {}
                other => return json!({ "cut": format!("{other:?}") }),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), wait).await.expect("no llegó nada")
}

async fn send(socket: &mut Socket, message: Value) {
    socket.send(Message::Text(message.to_string().into())).await.unwrap();
}

impl Setup {
    async fn get(&self, path: &str) -> reqwest::Response {
        reqwest::get(format!("{}{path}", self.base)).await.unwrap()
    }

    async fn pair(&self, name: &str) -> String {
        let body = json!({ "pin": "123456", "name": name }).to_string();
        let response =
            reqwest::Client::new().post(format!("{}/api/vincular", self.base)).body(body).send().await.unwrap();
        assert_eq!(response.status(), 200);
        response.json::<Value>().await.unwrap()["token"].as_str().unwrap().to_string()
    }

    async fn phone(&self, token: &str) -> Socket {
        let (mut socket, _) = connect_async(format!("{}/control-ws", self.ws)).await.unwrap();
        send(&mut socket, json!({ "t": "auth", "token": token })).await;
        socket
    }

    fn show(&self, body: &str) {
        self.pc.dispatch(&json!({ "type": "show-slide", "slide": {
            "body": body, "title": "", "media": { "kind": "video", "url": format!("cef-media://media/{HASH}.mp4"), "loop": true } } }));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sirve_las_paginas_y_nada_mas() {
    let pc = start_on_air().await;
    let page = pc.get("/").await;
    assert_eq!(page.headers()["content-type"], "text/html; charset=utf-8");
    let page = page.text().await.unwrap();
    assert!(page.starts_with("<!doctype html>") && page.contains("/pantalla.js"));
    assert_eq!(pc.get("/control").await.text().await.unwrap(), "control");
    assert_eq!(pc.get("/assets/app-1.wasm").await.headers()["content-type"], "application/wasm");
    assert_eq!(pc.get("/api/ceflyrics").await.json::<Value>().await.unwrap(), json!({ "app": "ceflyrics" }));
    for path in
        ["/media/..%2Fsecreto.db", "/secreto.db", "/assets/secreto.db", "/assets/..%5Csecreto.db", "/app.apk", "/ws"]
    {
        assert_eq!(pc.get(path).await.status(), 404, "{path}");
    }
    let post = reqwest::Client::new().post(format!("{}/", pc.base)).send().await.unwrap();
    assert_eq!(post.status(), 405);
}

#[tokio::test(flavor = "multi_thread")]
async fn los_videos_se_piden_por_partes() {
    let pc = start_on_air().await;
    let url = format!("{}/media/{HASH}.mp4", pc.base);
    let whole = reqwest::get(&url).await.unwrap();
    assert_eq!((whole.status().as_u16(), whole.headers()["content-type"].to_str().unwrap()), (200, "video/mp4"));
    assert_eq!(whole.headers()["accept-ranges"], "bytes");
    let part = |range: &'static str| reqwest::Client::new().get(&url).header("Range", range).send();
    let some = part("bytes=2-4").await.unwrap();
    assert_eq!((some.status().as_u16(), some.headers()["content-range"].to_str().unwrap()), (206, "bytes 2-4/10"));
    assert_eq!(some.text().await.unwrap(), "234");
    assert_eq!(part("bytes=10-").await.unwrap().status(), 416);
    let head = reqwest::Client::new().head(&url).send().await.unwrap();
    assert_eq!(head.headers()["content-length"], "10");
}

#[tokio::test(flavor = "multi_thread")]
async fn la_tele_recibe_lo_que_esta_al_aire() {
    let pc = start_on_air().await;
    let (mut tv, _) = connect_async(format!("{}/ws", pc.ws)).await.unwrap();
    assert_eq!(next(&mut tv).await, json!({ "t": "sound", "on": false }));
    assert_eq!(next(&mut tv).await["state"]["slide"], Value::Null);
    pc.show("Letra");
    let shown = next(&mut tv).await;
    assert_eq!(shown["state"]["slide"]["body"], "Letra");
    // La tele pide por http, no por el protocolo de adentro.
    assert_eq!(shown["state"]["slide"]["media"]["url"], format!("/media/{HASH}.mp4"));
    pc.server.set_sound(true);
    assert_eq!(next(&mut tv).await, json!({ "t": "sound", "on": true }));

    send(&mut tv, json!({ "t": "ping", "c": 12.5 })).await;
    let pong = next(&mut tv).await;
    assert!(pong["t"] == "pong" && pong["c"] == 12.5 && pong["s"].as_i64().unwrap() > 1_700_000_000_000);
    send(&mut tv, json!({ "t": "size", "w": 1280, "h": 720.4 })).await;
    let server = pc.server.clone();
    until("el tamaño", || server.info().screens.first().is_some_and(|s| (s.width, s.height) == (1280, 720))).await;
    tv.close(None).await.unwrap();
    until("la baja", || server.info().screens.is_empty()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn una_tele_sin_websocket_pregunta_y_cuenta_como_una() {
    let pc = start_on_air().await;
    pc.show("Letra");
    for _ in 0..3 {
        let reply = pc.get("/api/pantalla?w=1280&h=720&t=77").await;
        assert_eq!(reply.headers()["cache-control"], "no-store");
        let messages: Value = reply.json().await.unwrap();
        assert_eq!(messages[0]["t"], "sound");
        assert_eq!(messages[1]["state"]["slide"]["body"], "Letra");
        assert_eq!((&messages[2]["t"], &messages[2]["c"]), (&json!("pong"), &json!(77.0)));
    }
    let screens = pc.server.info().screens;
    assert_eq!((screens.len(), screens[0].width), (1, 1280));
}

#[tokio::test(flavor = "multi_thread")]
async fn el_celular_se_vincula_maneja_y_se_puede_echar() {
    let pc = start_on_air().await;
    let token = pc.pair("Celu").await;
    let mut phone = pc.phone(&token).await;
    assert_eq!(next(&mut phone).await["t"], "state");
    assert!(pc.server.info().devices[0].ip.is_some());

    let slide = json!({ "body": "Desde el celu", "title": "", "media": { "kind": "video", "url": format!("/media/{HASH}.mp4"), "loop": false } });
    send(&mut phone, json!({ "t": "dispatch", "a": { "type": "show-slide", "slide": slide } })).await;
    assert_eq!(next(&mut phone).await["state"]["slide"]["body"], "Desde el celu");
    let url = pc.pc.state().slide.unwrap().media.unwrap().url;
    assert_eq!(url, format!("cef-media://media/{HASH}.mp4"));

    send(&mut phone, json!({ "id": 1, "m": "eco", "a": ["x", 2] })).await;
    assert_eq!(next(&mut phone).await, json!({ "id": 1, "r": ["x", 2] }));
    send(&mut phone, json!({ "id": 2, "m": "inventado", "a": [] })).await;
    send(&mut phone, json!({ "id": 3, "m": "falla", "a": [] })).await;
    assert_eq!(next(&mut phone).await, json!({ "id": 3, "r": null }));
    pc.server.notify_list("timers");
    assert_eq!(next(&mut phone).await, json!({ "t": "timers" }));

    pc.server.unlink(1);
    assert_eq!(next(&mut phone).await, json!({ "close": 4001 }));
    let mut again = pc.phone(&token).await;
    assert_eq!(next(&mut again).await, json!({ "close": 4001 }));
    assert!(pc.server.info().devices.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn otra_pagina_abierta_en_la_red_no_le_habla_al_control() {
    let pc = start_on_air().await;
    let mut request = format!("{}/control-ws", pc.ws).into_client_request().unwrap();
    request.headers_mut().insert("origin", "http://otra.com".parse().unwrap());
    assert!(connect_async(request).await.unwrap_err().to_string().contains("401"));
    let wrong = reqwest::Client::new().post(format!("{}/api/vincular", pc.base)).body("basura").send().await.unwrap();
    assert_eq!(wrong.status(), 403);
    let long =
        reqwest::Client::new().post(format!("{}/api/vincular", pc.base)).body("x".repeat(500)).send().await.unwrap();
    assert_eq!(long.status(), 413);
}

#[tokio::test(flavor = "multi_thread")]
async fn exportar_importar_y_subir_piden_permiso_en_la_pc() {
    let pc = start_on_air().await;
    let token = pc.pair("Celu").await;
    let mut phone = pc.phone(&token).await;
    next(&mut phone).await;
    let asked = |count: usize| {
        let host = pc.pc.clone();
        async move {
            until("el pedido", || host.asked.lock().unwrap().len() == count).await;
            let last = host.asked.lock().unwrap().last().cloned();
            last.unwrap()
        }
    };

    send(&mut phone, json!({ "id": 1, "m": "data.request", "a": ["export"] })).await;
    let request = asked(1).await;
    assert_eq!(request.device.as_deref(), Some("Celu"));
    pc.server.answer(request.id, DataAnswer::Deny);
    assert_eq!(next(&mut phone).await, json!({ "id": 1, "r": { "denied": true } }));
    assert_eq!(pc.get("/api/datos/exportar?ticket=inventado").await.status(), 403);

    send(&mut phone, json!({ "id": 2, "m": "data.request", "a": ["export"] })).await;
    pc.server.answer(asked(2).await.id, DataAnswer::Always);
    let ticket = next(&mut phone).await["r"]["ticket"].as_str().unwrap().to_string();
    let file = pc.get(&format!("/api/datos/exportar?ticket={ticket}")).await;
    assert!(
        file.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment; filename=\"CEFLYRICS-datos-20")
    );
    assert_eq!(file.text().await.unwrap(), "copia");
    assert_eq!(pc.get(&format!("/api/datos/exportar?ticket={ticket}")).await.status(), 403);

    // Con "permitir siempre" ya no pregunta.
    send(&mut phone, json!({ "id": 3, "m": "data.request", "a": ["media", { "images": 1, "videos": 0, "bytes": 5 }] }))
        .await;
    let ticket = next(&mut phone).await["r"]["ticket"].as_str().unwrap().to_string();
    let upload = |name: &'static str| {
        let request = reqwest::Client::new().post(format!("{}/api/medios", pc.base));
        request.header("X-Ticket", &ticket).header("X-File-Name", name).body("bytes").send()
    };
    assert_eq!(upload("virus.exe").await.unwrap().status(), 415);
    assert_eq!(upload("..%2F..%5Cma%C3%B1ana%3A1.jpg").await.unwrap().json::<Value>().await.unwrap()["added"], 1);
    assert_eq!(*pc.pc.uploaded.lock().unwrap(), [("mañana_1.jpg".to_string(), "bytes".to_string())]);
    assert_eq!(upload("otra.jpg").await.unwrap().status(), 403);

    for (id, body, status) in [(4, "copia", 200), (5, "otra cosa", 400)] {
        send(&mut phone, json!({ "id": id, "m": "data.request", "a": ["import"] })).await;
        let ticket = next(&mut phone).await["r"]["ticket"].as_str().unwrap().to_string();
        let request = reqwest::Client::new().post(format!("{}/api/datos/importar", pc.base));
        assert_eq!(request.header("X-Ticket", ticket).body(body).send().await.unwrap().status(), status);
    }

    // Si el celular se va, el cartel de la PC se cierra solo.
    pc.server.set_always(1, false);
    send(&mut phone, json!({ "id": 6, "m": "data.request", "a": ["import"] })).await;
    let request = asked(3).await;
    drop(phone);
    let cancelled = asked(4).await;
    assert!(cancelled.cancelled && cancelled.id == request.id);
    let temp = pc.dir.path().join("tmp");
    until("limpiar los temporales", || std::fs::read_dir(&temp).unwrap().count() == 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn puerto_ocupado_apagar_y_puerto_corto() {
    let port = free_port();
    let blocker = TcpListener::bind(("0.0.0.0", port)).unwrap();
    let plain = free_port();
    let pc = start_on(port, json!({}), Some(plain)).await;
    let server = pc.server.clone();
    until("avisar que está ocupado", || server.info().status == LanStatus::Busy).await;
    drop(blocker);
    until("tomarlo al liberarse", || server.info().status == LanStatus::On).await;
    until("el puerto corto", || server.info().public_port == plain).await;
    assert_eq!(reqwest::get(format!("http://127.0.0.1:{plain}/api/ceflyrics")).await.unwrap().status(), 200);

    let (mut tv, _) = connect_async(format!("{}/ws", pc.ws)).await.unwrap();
    next(&mut tv).await;
    server.set_enabled(false).await;
    next(&mut tv).await;
    assert!(next(&mut tv).await.get("cut").is_some());
    assert_eq!((server.info().status, server.info().public_port), (LanStatus::Off, port));
    assert!(reqwest::get(&pc.base).await.is_err());
    server.set_enabled(true).await;
    until("volver", || server.info().status == LanStatus::On).await;

    let other = free_port();
    server.set_port(other).await;
    until("cambiar de puerto", || reqwest_ok(other)).await;
    assert!(reqwest::get(&pc.base).await.is_err());
    let info = server.info();
    assert!(!info.addresses.is_empty() && info.addresses[0].mac.len() == 17, "{:?}", info.addresses);
}

fn reqwest_ok(port: u16) -> bool {
    std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
}
