//! Actualizaciones desde GitHub, con el mismo `latest.yml` que ya publican las versiones anteriores.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use ceflyrics_core::api::{Update, UpdateStage};
use sha2::{Digest, Sha512};
use tauri::Manager;
use tauri::window::{ProgressBarState, ProgressBarStatus};

use crate::app::App;
use crate::windows;

const RELEASE: &str = "https://github.com/Dust-03/CEFLYRICS/releases/latest/download";
const FIRST_CHECK: Duration = Duration::from_secs(8);
// Si el programa se abre con Windows, internet puede tardar en estar.
const RETRIES: u32 = 3;
const RETRY_AFTER: Duration = Duration::from_secs(60);
const MAX_INSTALLER: u64 = 1024 * 1024 * 1024;

#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<(Release, UpdateStage)>>,
    /// Descargado y verificado, para instalar al cerrar.
    pending: Mutex<Option<PathBuf>>,
}

#[derive(Debug, Clone, PartialEq)]
struct Release {
    version: String,
    file: String,
    sha512: String,
    notes: Vec<String>,
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

// shortcut: solo claves sueltas de un renglón, como las escribe el instalador; con otro formato hace falta un lector de YAML.
fn parse_release(yaml: &str) -> Option<Release> {
    let line = |key: &str| yaml.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix(':')).map(str::trim);
    let value = |key: &str| line(key).map(|value| value.trim_matches(['\'', '"']).to_string());
    let notes = line("releaseNotes").and_then(|notes| serde_json::from_str::<String>(notes).ok()).unwrap_or_default();
    let release = Release {
        version: value("version")?,
        file: value("path")?,
        sha512: value("sha512")?,
        notes: notes.lines().filter_map(|note| Some(note.strip_prefix("- ")?.replace("**", ""))).collect(),
    };
    // El nombre termina en una dirección y en una ruta del disco.
    let safe = |ch: char| ch.is_ascii_alphanumeric() || ".-_".contains(ch);
    (release.file.ends_with(".exe") && release.file.chars().all(safe)).then_some(release)
}

fn is_newer(version: &str, current: &str) -> bool {
    let parts = |text: &str| -> Option<Vec<u32>> { text.split('.').map(|part| part.parse().ok()).collect() };
    matches!((parts(version), parts(current)), (Some(version), Some(current)) if version > current)
}

// En las pruebas la versión nueva la da un servidor propio, y nunca se ejecuta lo descargado.
fn test_source() -> Option<String> {
    std::env::var("CEF_UPDATE_URL").ok()
}

fn source() -> String {
    test_source().unwrap_or_else(|| RELEASE.into())
}

// Sin el desinstalador al lado, corre suelto: no hay nada que actualizar.
fn is_installed() -> bool {
    let uninstaller = |exe: PathBuf| exe.with_file_name("Uninstall CEFLYRICS.exe").is_file();
    std::env::current_exe().is_ok_and(uninstaller)
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("CEFLYRICS")
        .timeout_connect(Some(Duration::from_secs(20)))
        .build()
        .into()
}

fn latest() -> Result<Release, Failure> {
    let yaml = agent().get(format!("{}/latest.yml", source())).call()?.body_mut().read_to_string()?;
    parse_release(&yaml).ok_or_else(|| "No se entiende latest.yml".into())
}

/// Se fija una sola vez, al abrir el programa.
pub fn start(app: &Arc<App>) {
    if !is_installed() && test_source().is_none() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        for _ in 0..RETRIES {
            match latest() {
                Ok(release) if is_newer(&release.version, env!("CARGO_PKG_VERSION")) => {
                    return show(&app, Some((release, UpdateStage::Offered)));
                }
                Ok(_) => return,
                Err(_) => std::thread::sleep(RETRY_AFTER),
            }
        }
    });
}

fn show(app: &App, found: Option<(Release, UpdateStage)>) {
    *app.updates.found.lock().unwrap() = found;
    app.emit("update", &app.updates.offer());
}

fn show_stage(app: &App, release: &Release, stage: UpdateStage) {
    show(app, Some((release.clone(), stage)));
    if let Some(window) = windows::operator(&app.handle) {
        let (status, progress) = match stage {
            UpdateStage::Downloading(percent) => (ProgressBarStatus::Normal, Some(percent as u64)),
            _ => (ProgressBarStatus::None, None),
        };
        let _ = window.set_progress_bar(ProgressBarState { status: Some(status), progress });
    }
}

pub fn download(app: &App) {
    let release = {
        let mut found = app.updates.found.lock().unwrap();
        let Some((release, stage)) = found.as_mut() else { return };
        if !matches!(stage, UpdateStage::Offered | UpdateStage::Failed) {
            return;
        }
        *stage = UpdateStage::Downloading(0.0);
        release.clone()
    };
    let app = app.handle.state::<Arc<App>>().inner().clone();
    std::thread::spawn(move || {
        show_stage(&app, &release, UpdateStage::Downloading(0.0));
        let stage = match fetch(&app, &release) {
            Ok(installer) => {
                *app.updates.pending.lock().unwrap() = Some(installer);
                UpdateStage::Ready
            }
            Err(error) => {
                eprintln!("No se pudo descargar la actualización: {error}");
                UpdateStage::Failed
            }
        };
        show_stage(&app, &release, stage);
    });
}

/// Cierra el programa, lo actualiza y lo vuelve a abrir. Sin el permiso de Windows, todo queda como estaba.
pub fn install(app: &App) {
    let Some(installer) = app.updates.pending.lock().unwrap().take() else { return };
    if run_installer(&installer, "--updated /S --force-run") {
        app.handle.exit(0);
    } else {
        *app.updates.pending.lock().unwrap() = Some(installer);
    }
}

/// Lo que ya se descargó se instala igual al cerrar.
pub fn dismiss(app: &App) {
    show(app, None);
}

fn fetch(app: &App, release: &Release) -> Result<PathBuf, Failure> {
    let folder = app.user_data.join("actualizacion");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;
    let target = folder.join(&release.file);
    let mut response = agent().get(format!("{}/{}", source(), release.file)).call()?;
    let size = response.body().content_length().unwrap_or(0).max(1);
    let mut source = response.body_mut().with_config().limit(MAX_INSTALLER).reader();
    let sha512 = copy_with_hash(&mut source, &target, |done| {
        show_stage(app, release, UpdateStage::Downloading(done as f64 * 100.0 / size as f64))
    })?;
    if sha512 != release.sha512 {
        fs::remove_file(&target)?;
        return Err("La descarga no coincide con la publicada".into());
    }
    Ok(target)
}

fn copy_with_hash(source: &mut impl Read, target: &Path, mut on_progress: impl FnMut(u64)) -> std::io::Result<String> {
    let mut file = File::create(target)?;
    let mut hash = Sha512::new();
    let mut buffer = vec![0; 1024 * 1024];
    let mut done = 0;
    loop {
        let count = source.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        file.write_all(&buffer[..count])?;
        done += count as u64;
        on_progress(done);
    }
    file.sync_all()?;
    Ok(base64::engine::general_purpose::STANDARD.encode(hash.finalize()))
}

// El instalador necesita permiso de administrador: lo pide Windows con su propio aviso.
fn run_installer(installer: &Path, args: &str) -> bool {
    if test_source().is_some() {
        return false;
    }
    use std::os::windows::ffi::OsStrExt;
    let wide = |text: &std::ffi::OsStr| -> Vec<u16> { text.encode_wide().chain([0]).collect() };
    let (verb, file, args) = (wide("runas".as_ref()), wide(installer.as_os_str()), wide(args.as_ref()));
    // SAFETY: los tres textos terminan en cero y viven hasta que vuelve la llamada.
    let result = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

impl Updates {
    pub fn offer(&self) -> Option<Update> {
        let found = self.found.lock().unwrap();
        let (release, stage) = found.as_ref()?;
        Some(Update { version: release.version.clone(), notes: release.notes.clone(), stage: *stage })
    }

    /// Al cerrar el programa, instala en silencio lo que quedó descargado.
    pub fn install_pending(&self) {
        if let Some(installer) = self.pending.lock().unwrap().take() {
            run_installer(&installer, "--updated /S");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const YAML: &str = "version: 2.2.0\nfiles:\n  - url: CEFLYRICS-Instalador-2.2.0.exe\n    sha512: abc==\n    size: 10\npath: CEFLYRICS-Instalador-2.2.0.exe\nsha512: abc==\nreleaseDate: '2026-12-23T00:00:00.000Z'\n";

    #[test]
    fn lee_el_latest_yml_de_electron_builder() {
        let release = parse_release(YAML).unwrap();
        assert_eq!(release.version, "2.2.0");
        assert_eq!(release.file, "CEFLYRICS-Instalador-2.2.0.exe");
        assert_eq!(release.sha512, "abc==");
        assert_eq!(parse_release(&YAML.replace("path: ", "path: ../")), None);
        assert_eq!(parse_release("<html>"), None);
        assert!(release.notes.is_empty());
    }

    #[test]
    fn lee_las_novedades_que_agrega_el_instalador() {
        let yaml = format!("{YAML}releaseNotes: \"- Una: con \\\"comillas\\\".\\n- **Otra:** más.\\n\\nSuelto\"\n");
        let release = parse_release(&yaml).unwrap();
        assert_eq!(release.version, "2.2.0");
        assert_eq!(release.notes, ["Una: con \"comillas\".", "Otra: más."]);
    }

    #[test]
    fn solo_ofrece_versiones_mas_nuevas() {
        assert!(is_newer("2.10.0", "2.9.9"));
        assert!(!is_newer("2.2.0", "2.2.0"));
        assert!(!is_newer("2.1.8", "2.2.0"));
        assert!(!is_newer("2.3.0-beta", "2.2.0"));
    }
}
