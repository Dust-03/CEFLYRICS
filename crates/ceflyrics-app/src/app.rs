//! El estado del programa: lo que está al aire, los datos y la red.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use ceflyrics_core::api::{DataCounts, MediaAddResult, media_slide};
use ceflyrics_core::keys::{KeyAction, KeyButton, parse_key_buttons, pressed_index};
use ceflyrics_core::lan::{LanDataRequest, LanInfo};
use ceflyrics_core::media::{mime_for_extension, parse_range};
use ceflyrics_core::state::{Action, OnAirState, Slide, parse_action, reduce};
use ceflyrics_lan::{LanHost, LanOptions, LanServer};
use ceflyrics_store::backup::BackupService;
use ceflyrics_store::conversion::VideoQueue;
use ceflyrics_store::database::open_database;
use ceflyrics_store::media::MediaService;
use ceflyrics_store::settings::{KEY_BUTTONS_KEY, read_setting_value, write_setting};
use ceflyrics_store::themes::ThemeService;
use ceflyrics_store::video::Ffmpeg;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{AppHandle, Emitter};

use crate::copies::Copies;
use crate::updates::Updates;
use crate::windows::OutputState;

// WebView2 muestra los protocolos propios como http. Lo guardado sigue siendo cef-media://media/…, y se
// traduce solo al pasar por acá.
const STORED: &str = "cef-media://media/";
const SHOWN: &str = "http://cef-media.localhost/";
// Un video no se manda entero: WebView2 lo tendría todo en memoria. El navegador pide el resto solo.
const MAX_CHUNK: u64 = 2 * 1024 * 1024;

pub fn to_window(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".into()).replace(STORED, SHOWN)
}

pub fn from_window<T: Serialize + serde::de::DeserializeOwned>(value: T) -> T {
    let text = serde_json::to_string(&value).unwrap_or_default();
    if !text.contains(SHOWN) {
        return value;
    }
    serde_json::from_str(&text.replace(SHOWN, STORED)).unwrap_or(value)
}

pub fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |time| time.as_millis() as f64)
}

pub struct App {
    pub handle: AppHandle,
    pub user_data: PathBuf,
    pub media_folder: PathBuf,
    resources: PathBuf,
    db_file: PathBuf,
    // Para lo rápido. Lo que tarda (copias, medios) abre su propia conexión con `open_db`.
    db: Mutex<Connection>,
    on_air: Mutex<OnAirState>,
    // Se toma mientras se avisa un cambio, así todos los reciben en el mismo orden.
    sending: Mutex<()>,
    pub keys: Mutex<Vec<KeyButton>>,
    pub output: Mutex<OutputState>,
    pub updates: Updates,
    pub copies: Copies,
    videos: OnceLock<VideoQueue>,
    lan: OnceLock<LanServer>,
}

fn saved_keys(db: &Connection) -> ceflyrics_store::Result<Vec<KeyButton>> {
    Ok(parse_key_buttons(&read_setting_value(db, KEY_BUTTONS_KEY)?.unwrap_or(Value::Null)))
}

impl App {
    pub fn open(
        handle: &AppHandle,
        user_data: PathBuf,
        resources: PathBuf,
    ) -> Result<Arc<Self>, Box<dyn std::error::Error>> {
        let db_file = user_data.join("ceflyrics.db");
        // La primera vez se parte de la base de fábrica, que ya trae las biblias y su índice.
        let factory = resources.join("bibles.db");
        if !db_file.exists() && factory.exists() {
            let partial = user_data.join("ceflyrics.db.parcial");
            fs::copy(factory, &partial)?;
            fs::rename(partial, &db_file)?;
        }
        let db = open_database(&db_file)?;
        let keys = saved_keys(&db)?;
        Ok(Arc::new(Self {
            handle: handle.clone(),
            media_folder: user_data.join("media"),
            user_data,
            resources,
            db_file,
            db: Mutex::new(db),
            on_air: Default::default(),
            sending: Default::default(),
            keys: Mutex::new(keys),
            output: Default::default(),
            updates: Default::default(),
            copies: Default::default(),
            videos: OnceLock::new(),
            lan: OnceLock::new(),
        }))
    }

    pub fn start(self: &Arc<Self>) {
        let app = self.clone();
        let videos = VideoQueue::start(&self.db_file, &self.media_folder, self.ffmpeg(), move || app.changed("media"));
        match videos {
            Ok(videos) => {
                // Los videos cargados antes también se pasan a un formato que lea la tele.
                videos.convert_videos(None);
                let _ = self.videos.set(videos);
            }
            Err(error) => eprintln!("No se van a convertir videos: {error}"),
        }

        // Con uno del sistema elegido en las pruebas no se choca con el programa instalado.
        let port = |name: &str| std::env::var(name).ok()?.parse::<u16>().ok();
        let options = LanOptions {
            screen_folder: self.resources.join("lan"),
            control_page: self.resources.join("control/index.html"),
            assets_folder: self.resources.join("control/assets"),
            apk: self.resources.join("ceflyrics-control.apk"),
            temp_folder: self.user_data.clone(),
            port: port("CEF_LAN_PORT"),
            plain_port: port("CEF_LAN_PLAIN_PORT").or(Some(80)).filter(|port| *port != 0),
        };
        let runtime = tauri::async_runtime::handle().inner().clone();
        let lan = LanServer::new(options, self.clone(), runtime);
        lan.start();
        let _ = self.lan.set(lan);
    }

    pub fn stop(&self) {
        if let Some(lan) = self.lan.get() {
            lan.stop();
        }
        if let Some(videos) = self.videos.get() {
            videos.stop();
        }
        self.updates.install_pending();
    }

    pub fn lan(&self) -> &LanServer {
        self.lan.get().expect("La red arranca antes que las ventanas")
    }

    pub fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap()
    }

    pub fn open_db(&self) -> Result<Connection, String> {
        open_database(&self.db_file).map_err(|error| error.to_string())
    }

    fn ffmpeg(&self) -> Ffmpeg {
        Ffmpeg { program: self.resources.join("ffmpeg.exe") }
    }

    pub fn media<'a>(&self, db: &'a Connection) -> MediaService<'a> {
        let ffmpeg = self.ffmpeg();
        let mut media = MediaService::with_thumbnail(
            db,
            &self.media_folder,
            Box::new(move |file, kind| ffmpeg.thumbnail(file, kind)),
        );
        media.converting = self.videos.get().and_then(VideoQueue::converting);
        media
    }

    fn convert_videos(&self, ids: Option<Vec<i64>>) {
        if let Some(videos) = self.videos.get() {
            videos.convert_videos(ids);
        }
    }

    pub fn cancel_conversion(&self, id: i64) {
        if let Some(videos) = self.videos.get() {
            videos.cancel(id);
        }
    }

    pub fn emit(&self, event: &str, payload: &impl Serialize) {
        let _ = self.handle.emit_str(event, to_window(payload));
    }

    /// Cambió una lista ("media", "timers", "shortcuts", "themes", "songs"): la vuelven a pedir la PC y los
    /// celulares.
    pub fn changed(&self, list: &str) {
        self.emit(list, &Value::Null);
        if let Some(lan) = self.lan.get() {
            lan.notify_list(list);
        }
    }

    pub fn on_air(&self) -> OnAirState {
        self.on_air.lock().unwrap().clone()
    }

    pub fn dispatch(&self, action: Action) {
        let _sending = self.sending.lock().unwrap();
        let next = {
            let mut current = self.on_air.lock().unwrap();
            let next = reduce(&current, action);
            if next.rev == current.rev {
                return;
            }
            *current = next.clone();
            next
        };
        self.emit("state", &next);
        if let Some(lan) = self.lan.get() {
            lan.broadcast(&next);
        }
    }

    // Lo que llega de una pantalla o de un celular se valida antes de creerlo.
    pub fn dispatch_value(&self, input: &Value) {
        let action = match pressed_index(input) {
            Some(index) => self.pressed(index),
            None => parse_action(input),
        };
        if let Some(action) = action {
            self.dispatch(action);
        }
    }

    // Todos los botones de salida pasan por acá: la tecla, el de la consola y el del celular.
    fn pressed(&self, index: usize) -> Option<Action> {
        let button = self.keys.lock().unwrap().get(index)?.clone();
        if let Some(mode) = button.action.mode() {
            return Some(Action::ToggleMode { mode });
        }
        if button.action == KeyAction::Clear || button.is_on_air(&self.on_air()) {
            return Some(Action::Clear);
        }
        let db = self.db();
        if button.action == KeyAction::Media {
            let item = MediaService::new(&db, &self.media_folder).find(&button.media).ok()??;
            return Some(Action::ShowSlide { slide: media_slide(&item, true) });
        }
        if button.text.is_empty() {
            return None;
        }
        let themes = ThemeService::new(&db);
        let id = themes.assignment().ok()?.song;
        let theme = themes.list().ok()?.into_iter().find(|entry| entry.id == id).map(|entry| entry.theme);
        Some(Action::ShowSlide { slide: Slide { body: button.text, title: String::new(), theme, media: None } })
    }

    pub fn add_files(&self, files: &[PathBuf]) -> Result<MediaAddResult, String> {
        let db = self.open_db()?;
        let (result, copied) = self.media(&db).add(files).map_err(|error| error.to_string())?;
        if !copied.is_empty() {
            self.convert_videos(Some(copied));
            self.changed("media");
        }
        Ok(result)
    }

    pub fn export_to(&self, target: &Path) -> Result<DataCounts, String> {
        BackupService::new(&self.open_db()?, &self.media_folder).export(target).map_err(|error| error.to_string())
    }

    pub fn import_from(&self, source: &Path) -> Result<DataCounts, String> {
        let counts = BackupService::new(&self.open_db()?, &self.media_folder)
            .import(source)
            .map_err(|error| error.to_string())?;
        self.convert_videos(None);
        let keys = saved_keys(&self.db()).map_err(|error| error.to_string())?;
        *self.keys.lock().unwrap() = keys.clone();
        self.emit("keys", &keys);
        self.lan().notify_list("keys");
        for list in ["media", "themes", "timers", "shortcuts", "songs"] {
            self.changed(list);
        }
        Ok(counts)
    }

    /// Las fotos y videos van por un protocolo propio: las pantallas no leen el disco.
    pub fn serve_media(&self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let name = request.uri().path().trim_start_matches('/');
        let range = request.headers().get(header::RANGE).and_then(|value| value.to_str().ok());
        let file = MediaService::new(&self.db(), &self.media_folder).file_for_name(name);
        file.and_then(|file| read_media(&file, range).ok()).unwrap_or_else(|| {
            Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()).expect("respuesta fija")
        })
    }
}

fn read_media(file: &Path, range: Option<&str>) -> std::io::Result<Response<Vec<u8>>> {
    let mut source = File::open(file)?;
    let size = source.metadata()?.len();
    // Una copia vieja puede tener un archivo vacío: no hay nada que mostrar.
    if size == 0 {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    let ext = file.extension().and_then(|ext| ext.to_str()).unwrap_or("");
    let response = Response::builder()
        .header(header::CONTENT_TYPE, mime_for_extension(ext))
        .header(header::ACCEPT_RANGES, "bytes");
    let Some((start, length, partial)) = parse_range(range, size) else {
        let response = response.status(StatusCode::RANGE_NOT_SATISFIABLE);
        return response
            .header(header::CONTENT_RANGE, format!("bytes */{size}"))
            .body(Vec::new())
            .map_err(std::io::Error::other);
    };
    let length = if partial { length.min(MAX_CHUNK) } else { length };
    source.seek(SeekFrom::Start(start))?;
    let mut data = Vec::with_capacity(length as usize);
    source.take(length).read_to_end(&mut data)?;
    let response = if partial && !data.is_empty() {
        let range = format!("bytes {start}-{}/{size}", start + data.len() as u64 - 1);
        response.status(StatusCode::PARTIAL_CONTENT).header(header::CONTENT_RANGE, range)
    } else {
        response
    };
    response.body(data).map_err(std::io::Error::other)
}

impl LanHost for App {
    fn state(&self) -> OnAirState {
        self.on_air()
    }

    fn dispatch(&self, action: &Value) {
        self.dispatch_value(action);
    }

    fn call(&self, method: &str, args: &[Value]) -> Option<Result<Value, String>> {
        crate::methods::PHONE_METHODS.contains(&method).then(|| App::call(self, method, args))
    }

    fn read_setting(&self, key: &str) -> Option<Value> {
        read_setting_value(&self.db(), key).ok().flatten()
    }

    fn write_setting(&self, key: &str, value: Value) {
        if let Err(error) = write_setting(&self.db(), key, &value) {
            eprintln!("No se pudo guardar {key}: {error}");
        }
    }

    fn media_file(&self, name: &str) -> Option<PathBuf> {
        MediaService::new(&self.db(), &self.media_folder).file_for_name(name)
    }

    fn add_media(&self, file: &Path) -> Result<MediaAddResult, String> {
        self.add_files(&[file.to_path_buf()])
    }

    fn export_data(&self, target: &Path) -> Result<DataCounts, String> {
        self.export_to(target)
    }

    // Lo de la PC cambió entero: las ventanas se vuelven a abrir con los datos nuevos.
    fn import_data(&self, source: &Path) -> Result<DataCounts, String> {
        let counts = self.import_from(source)?;
        crate::windows::reload(&self.handle);
        Ok(counts)
    }

    fn on_change(&self, info: LanInfo) {
        self.emit("lan", &info);
    }

    fn ask_permission(&self, request: LanDataRequest) {
        self.emit("data-request", &request);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_video_se_manda_de_a_pedazos_con_206() {
        let folder = tempfile_folder();
        let file = folder.join("a.mp4");
        fs::write(&file, vec![7u8; (MAX_CHUNK + 10) as usize]).unwrap();
        let first = read_media(&file, Some("bytes=0-")).unwrap();
        assert_eq!(first.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(first.body().len() as u64, MAX_CHUNK);
        assert_eq!(
            first.headers()[header::CONTENT_RANGE],
            format!("bytes 0-{}/{}", MAX_CHUNK - 1, MAX_CHUNK + 10).as_str()
        );
        let rest = read_media(&file, Some(&format!("bytes={MAX_CHUNK}-"))).unwrap();
        assert_eq!(rest.body().len(), 10);
        fs::write(&file, "").unwrap();
        assert!(read_media(&file, None).is_err());
        fs::remove_dir_all(folder).unwrap();
    }

    fn tempfile_folder() -> PathBuf {
        let folder = std::env::temp_dir().join(format!("cef-medio-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn la_direccion_de_los_medios_se_traduce_ida_y_vuelta() {
        let stored = serde_json::json!({ "url": "cef-media://media/abc.mp4" });
        let shown = to_window(&stored);
        assert_eq!(shown, r#"{"url":"http://cef-media.localhost/abc.mp4"}"#);
        assert_eq!(from_window(serde_json::from_str::<Value>(&shown).unwrap()), stored);
    }
}
