//! La copia automática: una vez por semana guarda todos los datos en un archivo, y deja las últimas.
//!
//! No se anota cuándo se hizo: se mira qué copias hay en la carpeta. Si alguien las borra o cambia la
//! carpeta, se hace otra.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ceflyrics_core::api::AutoBackup;
use ceflyrics_store::settings::{read_setting, write_setting_owned};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};

use crate::app::App;
use crate::song_sources::roomiest_drive;

const KEY: &str = "auto-backup";
const FOLDER: &str = "Copias de CEFLYRICS";
const FIRST_LOOK: Duration = Duration::from_secs(60);
// Seguido, por si el programa queda abierto días o el pendrive se enchufa más tarde.
const LOOK_EVERY: Duration = Duration::from_secs(60 * 60);
const DAYS: i64 = 7;
const KEPT: usize = 4;

#[derive(Default)]
pub struct Copies {
    /// Se hace de a una.
    working: Mutex<()>,
    error: Mutex<Option<String>>,
}

#[derive(Serialize, Deserialize)]
struct Settings {
    on: bool,
    folder: PathBuf,
}

// Con el nombre de la PC: dos que comparten un pendrive no se borran las copias entre ellas.
fn prefix() -> String {
    format!("CEFLYRICS-automatica-{}-", std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into()))
}

fn date_of(name: &str, prefix: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(name.strip_prefix(prefix)?.strip_suffix(".ceflyrics")?, "%Y-%m-%d").ok()
}

/// Las copias de esta PC, de la más nueva a la más vieja. Lo demás que haya en la carpeta no se mira.
fn copies(names: impl Iterator<Item = String>, prefix: &str) -> Vec<(NaiveDate, String)> {
    let mut list: Vec<_> = names.filter_map(|name| Some((date_of(&name, prefix)?, name))).collect();
    list.sort_by(|one, other| other.cmp(one));
    list
}

fn copies_in(folder: &Path) -> Vec<(NaiveDate, String)> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    copies(files.filter_map(|file| file.file_name().into_string().ok()), &prefix())
}

// Quedan siempre `KEPT`. Si a la nueva le faltan archivos, en vez de la cuarta queda la más vieja, que
// puede tenerlos.
fn extra(mut list: Vec<(NaiveDate, String)>, is_complete: bool) -> Vec<(NaiveDate, String)> {
    if !is_complete && list.len() > KEPT {
        list.pop();
        return list.split_off(KEPT - 1);
    }
    list.split_off(KEPT.min(list.len()))
}

// Una con fecha de mañana es de cuando el reloj estaba mal: no cuenta.
fn is_due(last: Option<NaiveDate>, today: NaiveDate) -> bool {
    last.is_none_or(|last| !(0..DAYS).contains(&(today - last).num_days()))
}

fn default_folder(app: &App) -> PathBuf {
    if std::env::var_os("CEF_USER_DATA").is_some() {
        return app.user_data.join("copias");
    }
    // En otro disco, así sobrevive si se rompe el de los datos. Nunca en Documentos: puede subirse a OneDrive.
    let home = || std::env::var_os("USERPROFILE").map_or_else(|| app.user_data.clone(), PathBuf::from);
    roomiest_drive(&app.user_data).unwrap_or_else(home).join(FOLDER)
}

fn settings(app: &App) -> Result<Settings, String> {
    if let Some(saved) = read_setting(&app.db(), KEY).map_err(|error| error.to_string())? {
        return Ok(saved);
    }
    // Queda anotada: si después falta ese disco se avisa, en vez de empezar en otro.
    let first = Settings { on: true, folder: default_folder(app) };
    save(app, &first)?;
    Ok(first)
}

fn save(app: &App, settings: &Settings) -> Result<(), String> {
    write_setting_owned(&app.db(), KEY, settings).map_err(|error| error.to_string())
}

pub fn status(app: &App) -> Result<AutoBackup, String> {
    let Settings { on, folder } = settings(app)?;
    let last = copies_in(&folder).first().map(|(date, _)| date.format("%d/%m/%Y").to_string());
    let error = app.copies.error.lock().unwrap().clone().filter(|_| on);
    Ok(AutoBackup { on, folder: folder.display().to_string(), last, error })
}

fn tell(app: &App) {
    if let Ok(status) = status(app) {
        app.emit("auto-backup", &status);
    }
}

pub fn turn(app: &App, on: bool) -> Result<(), String> {
    save(app, &Settings { on, ..settings(app)? })?;
    tell(app);
    Ok(())
}

/// Con carpeta nueva la primera copia se hace en el momento: así se sabe que ahí se puede escribir.
pub fn move_to(app: &App, folder: PathBuf) -> Result<(), String> {
    save(app, &Settings { on: true, folder })?;
    copy(app)
}

/// Hace una copia ahora. Si falla, las anteriores quedan como estaban.
pub fn copy(app: &App) -> Result<(), String> {
    let _working = app.copies.working.lock().unwrap();
    let folder = settings(app)?.folder;
    let result = copy_to(app, &folder);
    *app.copies.error.lock().unwrap() = result.clone().err();
    tell(app);
    result
}

fn copy_to(app: &App, folder: &Path) -> Result<(), String> {
    let prefix = prefix();
    let failed = |error: String| format!("No se pudo hacer la copia en {}. {error}", folder.display());
    let hint = "Fijate que ese disco o pendrive esté enchufado, o elegí otra carpeta.";
    fs::create_dir_all(folder).map_err(|_| failed(hint.into()))?;
    // Lo que quedó a medias si se cerró el programa mientras copiaba.
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = file.file_name().into_string().unwrap_or_default();
        if name.strip_suffix(".parcial").is_some_and(|name| date_of(name, &prefix).is_some()) {
            let _ = fs::remove_file(file.path());
        }
    }
    let name = format!("{prefix}{}.ceflyrics", chrono::Local::now().format("%Y-%m-%d"));
    // SAFETY: cambia solo este hilo. Windows atiende antes al resto: copiar no traba un video al aire. Nada más que
    // mientras copia, que usa su propia conexión: con la de la consola tomada, la haría esperar.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
    let result = app.export_to(&folder.join(name));
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
    let missing = result.map_err(failed)?.missing;
    for (_, name) in extra(copies_in(folder), missing.is_empty()) {
        let _ = fs::remove_file(folder.join(name));
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!("La copia se hizo, pero faltan archivos en esta PC: {}.", missing.join(", ")))
}

// Sin nada cargado no se copia: en una PC recién instalada taparía las copias buenas.
fn has_data(app: &App) -> bool {
    let any = "SELECT EXISTS (SELECT 1 FROM songs) OR EXISTS (SELECT 1 FROM media)";
    app.db().query_row(any, [], |row| row.get(0)).unwrap_or(false)
}

pub fn start(app: &Arc<App>) {
    let app = app.clone();
    std::thread::spawn(move || {
        // Las pruebas no esperan un minuto.
        let first = std::env::var("CEF_BACKUP_WAIT").ok().and_then(|ms| ms.parse().ok()).map(Duration::from_millis);
        std::thread::sleep(first.unwrap_or(FIRST_LOOK));
        loop {
            if let Ok(Settings { on: true, folder }) = settings(&app) {
                let last = copies_in(&folder).first().map(|(date, _)| *date);
                if is_due(last, chrono::Local::now().date_naive()) && has_data(&app) {
                    let _ = copy(&app);
                }
            }
            std::thread::sleep(LOOK_EVERY);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn toca_copiar_una_vez_por_semana() {
        let today = day("2026-12-30");
        assert!(is_due(None, today));
        assert!(!is_due(Some(today), today));
        assert!(!is_due(Some(day("2026-12-24")), today));
        assert!(is_due(Some(day("2026-12-23")), today));
        assert!(is_due(Some(day("2027-06-01")), today));
    }

    #[test]
    fn quedan_cuatro_y_si_falta_algo_se_conserva_la_mas_vieja() {
        let list = |days: &[u32]| -> Vec<_> {
            days.iter().map(|day| (NaiveDate::from_ymd_opt(2026, 12, *day).unwrap(), String::new())).collect()
        };
        let days = |list: Vec<(NaiveDate, String)>| -> Vec<_> {
            list.iter().map(|(date, _)| date.format("%d").to_string()).collect()
        };
        assert!(extra(list(&[4, 3, 2, 1]), true).is_empty());
        assert_eq!(days(extra(list(&[6, 5, 4, 3, 2, 1]), true)), ["02", "01"]);
        assert!(extra(list(&[2, 1]), false).is_empty());
        assert!(extra(list(&[4, 3, 2, 1]), false).is_empty());
        assert_eq!(days(extra(list(&[5, 4, 3, 2, 1]), false)), ["02"]);
    }

    #[test]
    fn solo_mira_las_copias_de_esta_pc() {
        let names = [
            "CEFLYRICS-automatica-SALA-2026-12-09.ceflyrics",
            "CEFLYRICS-automatica-SALA-2026-12-30.ceflyrics",
            "CEFLYRICS-automatica-SALA-2026-12-16.ceflyrics.parcial",
            "CEFLYRICS-automatica-SALA-2-2026-12-16.ceflyrics",
            "CEFLYRICS-datos-2026-12-16.ceflyrics",
            "fotos.zip",
        ];
        let list = copies(names.into_iter().map(String::from), "CEFLYRICS-automatica-SALA-");
        let dates: Vec<_> = list.iter().map(|(date, _)| date.to_string()).collect();
        assert_eq!(dates, ["2026-12-30", "2026-12-09"]);
    }
}
