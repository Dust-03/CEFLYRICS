//! Los celulares que manejan lo que está al aire. Cada uno se vincula una vez con el PIN y un nombre,
//! y desde entonces entra con su propia llave, que se puede revocar desde la PC.

use std::collections::HashMap;

use ceflyrics_core::lan::{DataAction, LanDevice, MediaDetail, clean_device_name};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot};

pub const PIN_KEY: &str = "lan.pin";
pub const DEVICES_KEY: &str = "lan.devices";

const MAX_FAILURES: u32 = 5;
// Sumando todas las direcciones: cambiar de dirección no da muchos más intentos.
const MAX_TOTAL_FAILURES: u32 = 20;
const LOCK_MS: i64 = 60_000;
const TICKET_MS: i64 = 120_000;
// Subir varios videos por Wi-Fi puede tardar: el boleto de medios dura más y sirve una vez por archivo.
const MEDIA_TICKET_MS: i64 = 30 * 60_000;

/// Lo que se le manda a una conexión.
#[derive(Debug, Clone)]
pub enum Outgoing {
    Text(String),
    Close(u16),
}

pub type Sender = mpsc::UnboundedSender<Outgoing>;

// De cada celular se guarda solo la huella de su llave, nunca la llave.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: i64,
    pub name: String,
    token_hash: String,
    #[serde(default)]
    pub always_allow_data: bool,
}

pub struct Session {
    pub device_id: i64,
    pub ip: String,
    pub sender: Sender,
}

pub struct Request {
    pub device_id: i64,
    pub answer: oneshot::Sender<bool>,
}

struct Ticket {
    device_id: i64,
    action: DataAction,
    expires: i64,
    uses: i64,
}

#[derive(Default)]
struct Attempts {
    count: u32,
    locked_until: i64,
}

impl Attempts {
    // Suma un PIN equivocado; al llegar al tope bloquea un rato y vuelve a contar.
    fn fail(&mut self, max: u32, now: i64) {
        self.count += 1;
        if self.count >= max {
            self.count = 0;
            self.locked_until = now + LOCK_MS;
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PairError {
    Pin,
    Locked,
    Name,
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("Windows siempre da números al azar");
    bytes
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hash_of(text: &str) -> String {
    hex(&Sha256::digest(text))
}

pub fn new_pin() -> String {
    // Se descarta la punta que haría salir más seguido a los números bajos.
    loop {
        let number = u32::from_le_bytes(random());
        if number < 4_294_000_000 {
            return format!("{:06}", number % 1_000_000);
        }
    }
}

pub struct Control {
    pub pin: String,
    pub devices: Vec<Device>,
    pub sessions: HashMap<u64, Session>,
    pub requests: HashMap<i64, Request>,
    pub next_request: i64,
    failures: HashMap<String, Attempts>,
    all_failures: Attempts,
    tickets: HashMap<String, Ticket>,
}

impl Control {
    pub fn new(pin: Option<Value>, devices: Option<Value>) -> Self {
        Self {
            pin: pin.and_then(|pin| pin.as_str().map(String::from)).unwrap_or_else(new_pin),
            devices: devices.and_then(|devices| serde_json::from_value(devices).ok()).unwrap_or_default(),
            sessions: HashMap::new(),
            requests: HashMap::new(),
            next_request: 1,
            failures: HashMap::new(),
            all_failures: Attempts::default(),
            tickets: HashMap::new(),
        }
    }

    pub fn list(&self) -> Vec<LanDevice> {
        self.devices
            .iter()
            .map(|device| LanDevice {
                id: device.id,
                name: device.name.clone(),
                ip: self.sessions.values().find(|session| session.device_id == device.id).map(|s| s.ip.clone()),
                always_allow_data: device.always_allow_data,
            })
            .collect()
    }

    pub fn pair(&mut self, ip: &str, pin: &Value, name: &Value, now: i64) -> Result<String, PairError> {
        let record = self.failures.entry(ip.to_string()).or_default();
        if record.locked_until.max(self.all_failures.locked_until) > now {
            return Err(PairError::Locked);
        }
        // Se comparan las huellas: lo que tarde no dice nada del PIN.
        if pin.as_str().is_none_or(|pin| hash_of(pin) != hash_of(&self.pin)) {
            record.fail(MAX_FAILURES, now);
            self.all_failures.fail(MAX_TOTAL_FAILURES, now);
            return Err(PairError::Pin);
        }
        let name = clean_device_name(name).ok_or(PairError::Name)?;
        self.failures.remove(ip);
        let token = hex(&random::<32>());
        let id = self.devices.iter().map(|device| device.id).max().unwrap_or(0) + 1;
        self.devices.push(Device { id, name, token_hash: hash_of(&token), always_allow_data: false });
        Ok(token)
    }

    /// Saca un celular, y con él sus boletos y pedidos: el próximo vuelve a usar su número. Devuelve los
    /// pedidos que quedaron sin contestar.
    pub fn unlink(&mut self, id: i64) -> Vec<i64> {
        self.devices.retain(|device| device.id != id);
        self.tickets.retain(|_, ticket| ticket.device_id != id);
        self.requests.extract_if(|_, request| request.device_id == id).map(|(id, _)| id).collect()
    }

    pub fn device_with_token(&self, token: &str) -> Option<i64> {
        let hash = hash_of(token);
        self.devices.iter().find(|device| device.token_hash == hash).map(|device| device.id)
    }

    // Un boleto que se gasta: así la llave del celular no viaja en la dirección de la descarga.
    // Los de medios sirven para tantos archivos como pidió el celular, ni uno más.
    pub fn issue_ticket(&mut self, device_id: i64, action: DataAction, media: Option<MediaDetail>, now: i64) -> String {
        let ticket = hex(&random::<24>());
        let expires = now + if action == DataAction::Media { MEDIA_TICKET_MS } else { TICKET_MS };
        let uses = media.map_or(1, |media| media.images + media.videos);
        self.tickets.insert(ticket.clone(), Ticket { device_id, action, expires, uses });
        ticket
    }

    pub fn use_ticket(&mut self, ticket: &str, action: DataAction, now: i64) -> bool {
        let Some(mut entry) = self.tickets.remove(ticket) else {
            return false;
        };
        let valid = entry.action == action
            && entry.expires >= now
            && self.devices.iter().any(|device| device.id == entry.device_id);
        entry.uses -= 1;
        // Si le quedan archivos por subir, sigue valiendo.
        if valid && entry.uses > 0 {
            self.tickets.insert(ticket.to_string(), entry);
        }
        self.tickets.retain(|_, entry| entry.expires >= now);
        valid
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn control() -> Control {
        Control::new(Some(json!("123456")), None)
    }

    #[test]
    fn se_vincula_con_el_pin_y_solo_se_guarda_la_huella() {
        let mut control = control();
        let token = control.pair("a", &json!("123456"), &json!("  Celu   de Ana "), 0).unwrap();
        assert_eq!(control.list()[0].name, "Celu de Ana");
        assert_eq!(control.device_with_token(&token), Some(1));
        assert_eq!(control.device_with_token("otra"), None);
        assert!(!serde_json::to_string(&control.devices).unwrap().contains(&token));
        assert_eq!(control.pair("a", &json!("123456"), &json!("   "), 0), Err(PairError::Name));
        assert_eq!(control.pair("a", &json!(123456), &json!("x"), 0), Err(PairError::Pin));
    }

    #[test]
    fn lee_los_celulares_que_guardo_la_version_de_electron() {
        let hash = hash_of("llave");
        let saved = json!([{"id": 3, "name": "Vieja", "tokenHash": hash}, {"id": 4, "name": "B", "tokenHash": "x", "alwaysAllowData": true}]);
        let control = Control::new(Some(json!("000001")), Some(saved));
        assert_eq!(control.device_with_token("llave"), Some(3));
        assert!(!control.devices[0].always_allow_data && control.devices[1].always_allow_data);
    }

    #[test]
    fn cinco_pin_equivocados_bloquean_un_minuto_y_veinte_a_todos() {
        let mut control = control();
        for _ in 0..5 {
            assert_eq!(control.pair("a", &json!("0"), &json!("x"), 0), Err(PairError::Pin));
        }
        assert_eq!(control.pair("a", &json!("123456"), &json!("x"), 1), Err(PairError::Locked));
        assert!(control.pair("b", &json!("123456"), &json!("x"), 1).is_ok());
        assert!(control.pair("a", &json!("123456"), &json!("x"), LOCK_MS).is_ok());
        for index in 0..15 {
            let _ = control.pair(&format!("c{index}"), &json!("0"), &json!("x"), LOCK_MS);
        }
        assert_eq!(control.pair("nueva", &json!("123456"), &json!("x"), LOCK_MS + 1), Err(PairError::Locked));
    }

    #[test]
    fn el_boleto_se_gasta_vence_y_no_sirve_para_otra_cosa() {
        let mut control = control();
        control.pair("a", &json!("123456"), &json!("x"), 0).unwrap();
        let ticket = control.issue_ticket(1, DataAction::Export, None, 0);
        assert!(control.use_ticket(&ticket, DataAction::Export, 1));
        assert!(!control.use_ticket(&ticket, DataAction::Export, 1));

        let ticket = control.issue_ticket(1, DataAction::Export, None, 0);
        assert!(!control.use_ticket(&ticket, DataAction::Import, 1));
        assert!(!control.use_ticket(&ticket, DataAction::Export, 1));

        let ticket = control.issue_ticket(1, DataAction::Export, None, 0);
        assert!(!control.use_ticket(&ticket, DataAction::Export, TICKET_MS + 1));

        let two = MediaDetail { images: 1, videos: 1, bytes: 9 };
        let ticket = control.issue_ticket(1, DataAction::Media, Some(two), 0);
        assert!(control.use_ticket(&ticket, DataAction::Media, TICKET_MS + 1));
        assert!(control.use_ticket(&ticket, DataAction::Media, 1));
        assert!(!control.use_ticket(&ticket, DataAction::Media, 1));

        let ticket = control.issue_ticket(1, DataAction::Export, None, 0);
        control.devices.clear();
        assert!(!control.use_ticket(&ticket, DataAction::Export, 1));
    }

    #[test]
    fn lo_que_quedo_de_un_celular_desvinculado_no_pasa_al_siguiente() {
        let mut control = control();
        control.pair("a", &json!("123456"), &json!("x"), 0).unwrap();
        let ticket = control.issue_ticket(1, DataAction::Export, None, 0);
        let (answer, _answered) = oneshot::channel();
        control.requests.insert(7, Request { device_id: 1, answer });
        assert_eq!(control.unlink(1), [7]);
        control.pair("a", &json!("123456"), &json!("otro"), 0).unwrap();
        assert_eq!(control.list()[0].id, 1);
        assert!(control.requests.is_empty());
        assert!(!control.use_ticket(&ticket, DataAction::Export, 1));
    }

    #[test]
    fn el_pin_tiene_seis_cifras() {
        for _ in 0..200 {
            let pin = new_pin();
            assert!(pin.len() == 6 && pin.bytes().all(|byte| byte.is_ascii_digit()), "{pin}");
        }
    }
}
