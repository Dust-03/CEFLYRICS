//! Transmisión: lo que necesitan el servidor de la red y su menú.
//! Port de la parte pura de `src/shared/lan.ts`.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::util::{is_safe_integer, js_number, js_slice};

pub const DEFAULT_LAN_PORT: u16 = 8787;
pub const MAX_MEDIA_FILES: i64 = 100;
// Hasta cuántas canciones devuelve la lista; las dos pantallas lo avisan.
pub const MAX_SONG_RESULTS: usize = 300;
// Lo que espera la PC a que alguien conteste un pedido del celular, que a su vez espera un poco más.
pub const ASK_MS: u32 = 60_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanAddress {
    pub ip: String,
    pub adapter: String,
    pub mac: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanScreen {
    pub id: i64,
    pub ip: String,
    pub device: String,
    pub width: i64,
    pub height: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanStatus {
    On,
    Off,
    Busy,
}

// Un celular vinculado. Sin ip, no está conectado ahora. always_allow_data: exporta e importa sin preguntar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanDevice {
    pub id: i64,
    pub name: String,
    pub ip: Option<String>,
    pub always_allow_data: bool,
}

// Lo que un celular puede pedirle a la PC, y que la PC tiene que autorizar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataAction {
    Export,
    Import,
    Media,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataAnswer {
    Once,
    Always,
    Deny,
}

// Qué fotos y videos quiere mandar el celular, para que la PC sepa qué autoriza.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaDetail {
    pub images: i64,
    pub videos: i64,
    pub bytes: i64,
}

// Un pedido nuevo, o el aviso de que el celular se fue o tardó y el pedido ya no vale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanDataRequest {
    pub id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<DataAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaDetail>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanInfo {
    pub status: LanStatus,
    pub port: u16,
    // El que se escribe en la tele: el 80, que no hace falta poner, si está libre.
    pub public_port: u16,
    pub addresses: Vec<LanAddress>,
    pub previous_ip: Option<String>,
    pub screens: Vec<LanScreen>,
    pub sound: bool,
    pub pin: String,
    pub devices: Vec<LanDevice>,
    pub apk: bool,
}

// Lo que manda el celular no se cree tal cual: números enteros, sin negativos, y entre 1 y 100 archivos.
pub fn clean_media_detail(input: Option<&Value>) -> Option<MediaDetail> {
    let value = match input {
        Some(value) if !value.is_null() => value,
        _ => &Value::Object(serde_json::Map::new()),
    };
    let object = value.as_object();
    let count = |key: &str| -> i64 {
        let number = js_number(object.and_then(|object| object.get(key)));
        if is_safe_integer(number) && number >= 0.0 { number as i64 } else { -1 }
    };
    let images = count("images");
    let videos = count("videos");
    let bytes = count("bytes");
    let files = images + videos;
    if images < 0 || videos < 0 || bytes < 0 || !(1..=MAX_MEDIA_FILES).contains(&files) {
        return None;
    }
    Some(MediaDetail { images, videos, bytes })
}

// Por debajo de 1024 Windows suele negarlos.
pub fn parse_port(input: Option<&Value>) -> Option<u16> {
    let port = js_number(input);
    if port.is_finite() && port.fract() == 0.0 && (1024.0..=65535.0).contains(&port) { Some(port as u16) } else { None }
}

const MAX_NAME: usize = 30;

// Vacío o solo espacios no vale: el nombre es lo que permite reconocerlo después en la PC.
pub fn clean_device_name(input: &Value) -> Option<String> {
    let text = input.as_str()?;
    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
    let collapsed = SPACES.replace_all(text.trim(), " ");
    let name = js_slice(&collapsed, MAX_NAME);
    if name.is_empty() { None } else { Some(name) }
}

pub fn lan_address(ip: &str, port: u16) -> String {
    if port == 80 { ip.to_string() } else { format!("{ip}:{port}") }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkInterface {
    pub address: String,
    pub family: String,
    pub internal: bool,
    pub mac: String,
}

fn virtual_re() -> &'static Regex {
    static VIRTUAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)vmware|virtualbox|vbox|hyper-v|vethernet|wsl|docker|loopback|tailscale|zerotier|hamachi|bluetooth",
        )
        .unwrap()
    });
    &VIRTUAL
}

fn network_rank(ip: &str) -> u8 {
    if ip.starts_with("192.168.") {
        return 0;
    }
    if ip.starts_with("10.") {
        return 1;
    }
    let mut parts = ip.split('.');
    if parts.next().is_some() {
        if let Some(second) = parts.next().and_then(|part| part.parse::<u16>().ok()) {
            if ip.starts_with("172.") && (16..=31).contains(&second) {
                return 2;
            }
        }
    }
    3
}

// Las direcciones de esta PC en la red, primero la que más probablemente vea la tele.
pub fn list_addresses(interfaces: &[(String, Vec<NetworkInterface>)]) -> Vec<LanAddress> {
    let mut found: Vec<LanAddress> = Vec::new();
    for (adapter, entries) in interfaces {
        for entry in entries {
            let ipv4 = entry.family == "IPv4" || entry.family == "4";
            if ipv4 && !entry.internal && !entry.address.starts_with("169.254.") {
                found.push(LanAddress { ip: entry.address.clone(), adapter: adapter.clone(), mac: entry.mac.clone() });
            }
        }
    }
    let real: Vec<LanAddress> =
        found.iter().filter(|address| !virtual_re().is_match(&address.adapter)).cloned().collect();
    let mut result = if real.is_empty() { found } else { real };
    result.sort_by_key(|address| network_rank(&address.ip));
    result
}

pub fn device_name(user_agent: &str) -> &'static str {
    static RULES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
        let rules: Vec<(&str, &'static str)> = vec![
            (r"tizen|samsung", "Tele Samsung"),
            (r"web0s|webos|netcast", "Tele LG"),
            (r"android.*(tv|aft|box)|bravia|googletv", "Android TV"),
            (r"iphone|ipad", "iPhone o iPad"),
            (r"android", "Android"),
            (r"windows", "PC con Windows"),
            (r"macintosh", "Mac"),
            (r"tv", "Tele"),
        ];
        // Los UA suelen estar en mayúsculas y minúsculas: usamos el original con (?i).
        rules.into_iter().map(|(pattern, name)| (Regex::new(&format!("(?i){pattern}")).unwrap(), name)).collect()
    });
    for (pattern, name) in RULES.iter() {
        if pattern.is_match(user_agent) {
            return name;
        }
    }
    "Navegador"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(address: &str, family: &str, internal: bool, mac: &str) -> NetworkInterface {
        NetworkInterface { address: address.into(), family: family.into(), internal, mac: mac.into() }
    }

    #[test]
    fn puerto() {
        assert_eq!(parse_port(Some(&json!("8787"))), Some(8787));
        assert_eq!(parse_port(Some(&json!(1024))), Some(1024));
        assert_eq!(parse_port(Some(&json!(65535))), Some(65535));
        for bad in [json!("80"), json!(1023), json!(65536), json!("abc"), json!(""), Value::Null, json!(8787.5)] {
            assert_eq!(parse_port(Some(&bad)), None, "{bad}");
        }
        assert_eq!(parse_port(None), None);
        assert_eq!(lan_address("192.168.1.39", 8787), "192.168.1.39:8787");
        assert_eq!(lan_address("192.168.1.39", 80), "192.168.1.39");
    }

    #[test]
    fn direcciones_de_la_pc() {
        let list = list_addresses(&[
            (
                "Ethernet".into(),
                vec![
                    entry("fe80::1", "IPv6", false, "aa"),
                    entry("169.254.10.2", "IPv4", false, "aa"),
                    entry("192.168.1.39", "IPv4", false, "11:22:33:44:55:66"),
                ],
            ),
            ("Loopback Pseudo-Interface 1".into(), vec![entry("127.0.0.1", "IPv4", true, "aa")]),
        ]);
        assert_eq!(
            list,
            vec![LanAddress { ip: "192.168.1.39".into(), adapter: "Ethernet".into(), mac: "11:22:33:44:55:66".into() }]
        );

        let list = list_addresses(&[
            ("vEthernet (WSL)".into(), vec![entry("172.20.0.1", "IPv4", false, "")]),
            ("VMware Network Adapter VMnet8".into(), vec![entry("192.168.80.1", "IPv4", false, "")]),
            ("Wi-Fi".into(), vec![entry("10.0.0.5", "IPv4", false, "")]),
        ]);
        assert_eq!(list.iter().map(|a| a.ip.as_str()).collect::<Vec<_>>(), ["10.0.0.5"]);

        assert_eq!(
            list_addresses(&[("vEthernet (Puente)".into(), vec![entry("192.168.1.2", "IPv4", false, "")])]).len(),
            1
        );

        let list = list_addresses(&[
            ("A".into(), vec![entry("10.1.1.1", "IPv4", false, "")]),
            ("B".into(), vec![entry("172.16.0.4", "IPv4", false, "")]),
            ("C".into(), vec![entry("192.168.0.9", "IPv4", false, "")]),
        ]);
        assert_eq!(list.iter().map(|a| a.ip.as_str()).collect::<Vec<_>>(), ["192.168.0.9", "10.1.1.1", "172.16.0.4"]);
        assert!(list_addresses(&[]).is_empty());
    }

    #[test]
    fn nombre_de_la_pantalla() {
        assert_eq!(device_name("Mozilla/5.0 (SMART-TV; Linux; Tizen 6.0) AppleWebKit"), "Tele Samsung");
        assert_eq!(device_name("Mozilla/5.0 (Web0S; Linux/SmartTV) AppleWebKit"), "Tele LG");
        assert_eq!(device_name("Mozilla/5.0 (Linux; Android 9; BRAVIA 4K) AppleWebKit"), "Android TV");
        assert_eq!(device_name("Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit"), "Android");
        assert_eq!(device_name("algo desconocido"), "Navegador");
    }

    #[test]
    fn detalle_de_medios() {
        assert_eq!(
            clean_media_detail(Some(&json!({"images": 2, "videos": 1, "bytes": 300}))),
            Some(MediaDetail { images: 2, videos: 1, bytes: 300 })
        );
        assert_eq!(clean_media_detail(Some(&json!({"images": 0, "videos": 0, "bytes": 0}))), None);
        assert_eq!(clean_media_detail(Some(&json!({"images": 0, "videos": 0, "bytes": 10}))), None);
        assert_eq!(clean_media_detail(Some(&json!({"images": 60, "videos": 41, "bytes": 10}))), None);
        assert_eq!(clean_media_detail(Some(&json!({"images": -1, "videos": 1, "bytes": 10}))), None);
        assert_eq!(clean_media_detail(None), None);
        assert_eq!(clean_device_name(&json!("  Tele   Sala  ")), Some("Tele Sala".into()));
        assert_eq!(clean_device_name(&json!("   ")), None);
        assert_eq!(clean_device_name(&json!(5)), None);
    }
}
