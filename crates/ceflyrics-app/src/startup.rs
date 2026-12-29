//! Abrir el programa al iniciar Windows. Se anota en el registro del usuario, donde también lo muestra
//! el Administrador de tareas; no hay nada guardado aparte.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
// Si se lo desactivó desde el Administrador de tareas, queda anotado acá y le gana a lo otro.
// shortcut: esa desactivación no se refleja en la casilla; leerla si alguien se confunde.
const TURNED_OFF: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Con datos aparte (las pruebas) no se pisa lo del programa instalado.
fn name() -> &'static str {
    if std::env::var_os("CEF_USER_DATA").is_some() { "CEFLYRICS pruebas" } else { "CEFLYRICS" }
}

pub fn is_on() -> bool {
    has(name())
}

pub fn set(on: bool) -> Result<(), String> {
    if !on {
        return remove(RUN, name());
    }
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    remove(TURNED_OFF, name())?;
    write(name(), &format!("\"{}\"", program.display()))
}

fn has(name: &str) -> bool {
    let (key, name) = (wide(RUN), wide(name));
    // SAFETY: los textos terminan en cero; sin destino, solo dice si está.
    let result = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut())
    };
    result == ERROR_SUCCESS
}

fn write(name: &str, command: &str) -> Result<(), String> {
    let (key, name, command) = (wide(RUN), wide(name), wide(command));
    let bytes = (command.len() * 2) as u32;
    // SAFETY: los textos terminan en cero y `bytes` es el largo de `command`, con su cero.
    let result = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, command.as_ptr().cast(), bytes)
    };
    check(result)
}

fn remove(key: &str, name: &str) -> Result<(), String> {
    let (key, name) = (wide(key), wide(name));
    // SAFETY: los textos terminan en cero.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        result => check(result),
    }
}

fn check(result: u32) -> Result<(), String> {
    if result == ERROR_SUCCESS {
        return Ok(());
    }
    Err(format!("Windows no dejó cambiar el inicio automático (error {result})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn se_anota_y_se_borra() {
        let name = "CEFLYRICS prueba de cargo";
        write(name, "\"D:\\Con espacios\\CEFLYRICS.exe\"").unwrap();
        assert!(has(name));
        remove(RUN, name).unwrap();
        assert!(!has(name));
        // Quitarlo dos veces no es un error.
        remove(RUN, name).unwrap();
    }
}
