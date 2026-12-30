//! De dónde traer canciones que ya están en esta PC: los discos y Holyrics abierto.

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::Duration;

use serde_json::{Value, json};
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW};
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};

pub const HOLYRICS_PORT: u16 = 8091;
const MAX_ANSWER: u64 = 200 * 1024 * 1024;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn drives_of(kinds: &'static [u32]) -> impl Iterator<Item = String> {
    // SAFETY: es un texto UTF-16 terminado en cero, que vive durante la llamada.
    let is_kind = |root: &String| kinds.contains(&unsafe { GetDriveTypeW(wide(root).as_ptr()) });
    ('A'..='Z').map(|letter| format!("{letter}:\\")).filter(is_kind)
}

// Los de red no: pueden tardar minutos en contestar.
fn drives() -> impl Iterator<Item = PathBuf> {
    drives_of(&[DRIVE_FIXED, DRIVE_REMOVABLE]).map(PathBuf::from)
}

/// El disco fijo con más lugar que no sea el de `other_than`.
pub fn roomiest_drive(other_than: &Path) -> Option<PathBuf> {
    let free = |root: &String| {
        let mut bytes = 0;
        // SAFETY: el texto termina en cero y `bytes` vive durante la llamada; lo demás no se pide.
        unsafe { GetDiskFreeSpaceExW(wide(root).as_ptr(), &mut bytes, null_mut(), null_mut()) };
        bytes
    };
    drives_of(&[DRIVE_FIXED]).filter(|root| !other_than.starts_with(root)).max_by_key(free).map(PathBuf::from)
}

/// Primero lo que está a mano: Escritorio, Documentos y Descargas.
pub fn places() -> Vec<PathBuf> {
    let homes = ["OneDrive", "USERPROFILE"].into_iter().filter_map(std::env::var_os).map(PathBuf::from);
    let near = homes
        .flat_map(|home| ["Desktop", "Escritorio", "Documents", "Documentos", "Downloads"].map(|name| home.join(name)));
    near.filter(|folder| folder.is_dir()).chain(drives()).collect()
}

/// Solo mira si la carpeta existe o si contesta: no abre nada de Holyrics.
pub fn has_holyrics() -> bool {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, HOLYRICS_PORT));
    drives().any(|drive| Path::new(&drive).join("Holyrics").is_dir())
        || TcpStream::connect_timeout(&address, Duration::from_millis(300)).is_ok()
}

/// Las canciones de Holyrics abierto en esta PC, por su API pública:
/// https://github.com/holyrics/API-Server. La clave no se guarda.
pub fn holyrics_songs(port: u16, token: &str) -> Result<Vec<Value>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into();
    let ask = |action: &str, body: Value| -> Result<Value, String> {
        let mut response = agent
            .post(format!("http://127.0.0.1:{port}/api/{action}"))
            .query("token", token)
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(|_| {
                "Holyrics no contesta. Fijate que esté abierto, con API Server prendido, y que el puerto sea el mismo."
            })?;
        let text = response.body_mut().with_config().limit(MAX_ANSWER).read_to_string();
        let answer: Value = text
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .ok_or("Lo que contestó no parece Holyrics. Revisá el puerto.")?;
        if answer["status"] == "ok" {
            return Ok(answer["data"].clone());
        }
        let error = &answer["error"];
        Err(if error == "invalid token" {
            "Holyrics no reconoce esa clave. Copiala de nuevo.".into()
        } else if error.get("unauthorized_actions").is_some() || error["code"] == 401 {
            "A esa clave le falta permiso. En Holyrics, marcale GetSongs y GetSong.".into()
        } else {
            let reason = error.get("message").unwrap_or(error);
            format!("Holyrics contestó: {}", reason.as_str().map_or_else(|| reason.to_string(), String::from))
        })
    };
    let has_lyrics = |song: &Value| song["slides"].is_array();
    let Value::Array(mut songs) = ask("GetSongs", json!({}))? else {
        return Err("Lo que contestó no parece Holyrics. Revisá el puerto.".into());
    };
    // Si la lista llega sin letras, se piden de a una.
    for song in songs.iter_mut().filter(|song| !has_lyrics(song)) {
        let full = ask("GetSong", json!({ "id": song["id"] }))?;
        if !has_lyrics(&full) {
            return Err("Esta versión de Holyrics no entrega las letras: hace falta la 2.21 o una más nueva.".into());
        }
        *song = full;
    }
    Ok(songs)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn el_disco_de_las_copias_no_es_el_de_los_datos() {
        for root in drives_of(&[DRIVE_FIXED]).map(PathBuf::from) {
            let other = roomiest_drive(&root.join("Users"));
            eprintln!("{} -> {other:?}", root.display());
            assert_ne!(other, Some(root));
        }
    }

    // Un Holyrics de mentira, armado con los ejemplos de su documentación pública.
    fn fake(answers: Vec<Value>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let run = move || {
            let mut requests = Vec::new();
            for answer in answers {
                let (stream, _) = server.accept().unwrap();
                let mut reader = BufReader::new(stream);
                let (mut first, mut length) = (String::new(), 0);
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                requests.push(format!("{} {}", first.trim(), String::from_utf8(body).unwrap()));
                let body = answer.to_string();
                let head = format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
                reader.into_inner().write_all((head + &body).as_bytes()).unwrap();
            }
            requests
        };
        (port, std::thread::spawn(run))
    }

    #[test]
    fn pide_la_letra_de_las_que_llegan_sin_ella() {
        let full = |id: &str| json!({ "id": id, "title": "Una", "slides": [{ "text": "Letra" }] });
        let (port, server) = fake(vec![
            json!({ "status": "ok", "data": [full("1"), { "id": "2", "title": "Otra" }] }),
            json!({ "status": "ok", "data": full("2") }),
        ]);
        let songs = holyrics_songs(port, "a&b c").unwrap();
        assert_eq!(songs, [full("1"), full("2")]);
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("POST /api/GetSongs?token=a%26b%20c "), "{}", requests[0]);
        assert!(requests[1].contains("/api/GetSong?") && requests[1].ends_with(r#"{"id":"2"}"#), "{}", requests[1]);
    }

    #[test]
    fn dice_que_paso_cuando_no_se_puede() {
        for (error, expected) in [
            (json!("invalid token"), "no reconoce esa clave"),
            (json!({ "unauthorized_actions": "GetSongs", "request_status": "pending" }), "le falta permiso"),
            (json!({ "code": 9, "message": "Device disconnected" }), "Device disconnected"),
        ] {
            let (port, server) = fake(vec![json!({ "status": "error", "error": error })]);
            assert!(holyrics_songs(port, "x").unwrap_err().contains(expected));
            server.join().unwrap();
        }
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(holyrics_songs(port, "x").unwrap_err().contains("no contesta"));
    }
}
