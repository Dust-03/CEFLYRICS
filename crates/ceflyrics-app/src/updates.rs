//! Actualizaciones desde GitHub, con el mismo `latest.yml` que ya publican las versiones anteriores.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use ceflyrics_core::api::UpdateCheck;
use sha2::{Digest, Sha512};
use tauri::Manager;
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::app::App;
use crate::windows;

const RELEASE: &str = "https://github.com/Dust-03/CEFLYRICS/releases/latest/download";
const FIRST_CHECK: Duration = Duration::from_secs(8);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_INSTALLER: u64 = 1024 * 1024 * 1024;

#[derive(Default)]
pub struct Updates {
    // Hay una pregunta o una descarga en curso: no se empieza otra.
    busy: AtomicBool,
    /// Descargado y verificado, para instalar al cerrar.
    pending: Mutex<Option<PathBuf>>,
}

#[derive(Debug, PartialEq)]
struct Release {
    version: String,
    file: String,
    sha512: String,
}

type Failure = Box<dyn std::error::Error + Send + Sync>;

// shortcut: solo las tres claves sueltas que escribe electron-builder; con otro formato hace falta un lector de YAML.
fn parse_release(yaml: &str) -> Option<Release> {
    let value = |key: &str| {
        let line = yaml.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))?;
        Some(line.trim().trim_matches(['\'', '"']).to_string())
    };
    let release = Release { version: value("version")?, file: value("path")?, sha512: value("sha512")? };
    // El nombre termina en una dirección y en una ruta del disco.
    let safe = |ch: char| ch.is_ascii_alphanumeric() || ".-_".contains(ch);
    (release.file.ends_with(".exe") && release.file.chars().all(safe)).then_some(release)
}

fn is_newer(version: &str, current: &str) -> bool {
    let parts = |text: &str| -> Option<Vec<u32>> { text.split('.').map(|part| part.parse().ok()).collect() };
    matches!((parts(version), parts(current)), (Some(version), Some(current)) if version > current)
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
    let yaml = agent().get(format!("{RELEASE}/latest.yml")).call()?.body_mut().read_to_string()?;
    parse_release(&yaml).ok_or_else(|| "No se entiende latest.yml".into())
}

/// La búsqueda a mano. Si hay una versión nueva, ofrece descargarla.
pub fn check(app: &App) -> UpdateCheck {
    if !is_installed() {
        return UpdateCheck::Dev;
    }
    match latest() {
        Ok(release) if is_newer(&release.version, env!("CARGO_PKG_VERSION")) => {
            let app = app.handle.state::<Arc<App>>().inner().clone();
            std::thread::spawn(move || offer(&app, release));
            UpdateCheck::Available
        }
        Ok(_) => UpdateCheck::Latest,
        Err(_) => UpdateCheck::Error,
    }
}

pub fn start(app: &Arc<App>) {
    if !is_installed() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            check(&app);
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

fn progress(app: &App, percent: Option<f64>) {
    app.emit("update-progress", &percent);
    if let Some(window) = windows::operator(&app.handle) {
        let status = if percent.is_some() { ProgressBarStatus::Normal } else { ProgressBarStatus::None };
        let _ = window.set_progress_bar(ProgressBarState {
            status: Some(status),
            progress: percent.map(|percent| percent as u64),
        });
    }
}

fn ask(app: &App, title: &str, message: String, yes: &str, no: &str) -> bool {
    let buttons = MessageDialogButtons::OkCancelCustom(yes.into(), no.into());
    let dialog = app.handle.dialog().message(message).title(title).buttons(buttons);
    match windows::operator(&app.handle) {
        Some(window) => dialog.parent(&window).blocking_show(),
        None => dialog.blocking_show(),
    }
}

fn offer(app: &App, release: Release) {
    if app.updates.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let version = &release.version;
    let wanted = ask(
        app,
        "Actualización disponible",
        format!(
            "Hay una nueva versión de CEFLYRICS ({version}).\n\n¿Querés descargarla ahora? La versión actual seguirá \
             funcionando mientras se descarga."
        ),
        "Descargar",
        "Más tarde",
    );
    if wanted {
        let installer = download(app, &release);
        progress(app, None);
        match installer {
            Ok(installer) => {
                *app.updates.pending.lock().unwrap() = Some(installer.clone());
                let now = ask(
                    app,
                    "Actualización descargada",
                    format!(
                        "CEFLYRICS {version} está lista.\n\nSi la instalás ahora, el programa se cierra, se actualiza \
                         solo y vuelve a abrirse. Windows te va a pedir permiso. También se puede instalar al cerrar \
                         el programa."
                    ),
                    "Reiniciar e instalar",
                    "Instalar al cerrar",
                );
                if now {
                    app.updates.pending.lock().unwrap().take();
                    if run_installer(&installer, "--updated /S --force-run") {
                        app.handle.exit(0);
                    }
                }
            }
            Err(error) => {
                eprintln!("No se pudo descargar la actualización: {error}");
                let message = "No se pudo descargar la actualización. Podés intentarlo de nuevo más tarde.";
                let dialog = app.handle.dialog().message(message).title("No se pudo descargar");
                dialog.kind(MessageDialogKind::Warning).blocking_show();
            }
        }
    }
    app.updates.busy.store(false, Ordering::SeqCst);
}

fn download(app: &App, release: &Release) -> Result<PathBuf, Failure> {
    let folder = app.user_data.join("actualizacion");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;
    let target = folder.join(&release.file);
    progress(app, Some(0.0));
    let mut response = agent().get(format!("{RELEASE}/{}", release.file)).call()?;
    let size = response.body().content_length().unwrap_or(0).max(1);
    let mut source = response.body_mut().with_config().limit(MAX_INSTALLER).reader();
    let sha512 = copy_with_hash(&mut source, &target, |done| progress(app, Some(done as f64 * 100.0 / size as f64)))?;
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
    }

    #[test]
    fn solo_ofrece_versiones_mas_nuevas() {
        assert!(is_newer("2.10.0", "2.9.9"));
        assert!(!is_newer("2.2.0", "2.2.0"));
        assert!(!is_newer("2.1.8", "2.2.0"));
        assert!(!is_newer("2.3.0-beta", "2.2.0"));
    }
}
