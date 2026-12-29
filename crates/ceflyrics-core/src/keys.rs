//! Botones de salida de la columna "Al aire": cada uno con su nombre, su tecla y lo que hace.
//! Port de `src/shared/keys.ts`.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::state::{OnAirState, OutputMode, OverrideMode};
use crate::timers::TimerLayout;
use crate::util::js_slice;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyAction {
    Wallpaper,
    Background,
    Black,
    Clear,
    Text,
    Media,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyButton {
    pub label: String,
    pub key: String,
    pub action: KeyAction,
    /// Lo que muestra un botón de texto.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// El hash de la foto o el video: no cambia al convertirlo ni al pasarlo a otra PC, y el id sí.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub media: String,
}

impl KeyButton {
    pub fn new(label: &str, key: &str, action: KeyAction) -> Self {
        Self { label: label.into(), key: key.into(), action, text: String::new(), media: String::new() }
    }

    /// Se está viendo lo que pone este botón: apretarlo otra vez lo saca.
    pub fn is_on_air(&self, state: &OnAirState) -> bool {
        if let Some(mode) = self.action.mode() {
            return state.mode == OutputMode::from_override(mode);
        }
        let covered = state.shown_timer.as_ref().is_some_and(|shown| shown.layout == TimerLayout::Full);
        let Some(slide) = state.slide.as_ref().filter(|_| state.mode == OutputMode::Live && !covered) else {
            return false;
        };
        match (self.action, &slide.media) {
            (KeyAction::Text, None) => slide.title.is_empty() && slide.body == self.text,
            (KeyAction::Media, Some(media)) => !self.media.is_empty() && media_hash(&media.url) == self.media,
            _ => false,
        }
    }
}

impl KeyAction {
    pub fn mode(self) -> Option<OverrideMode> {
        match self {
            KeyAction::Wallpaper => Some(OverrideMode::Wallpaper),
            KeyAction::Background => Some(OverrideMode::Background),
            KeyAction::Black => Some(OverrideMode::Black),
            KeyAction::Clear | KeyAction::Text | KeyAction::Media => None,
        }
    }

    /// El nombre de un botón al que no se le puso ninguno.
    pub fn short_name(self) -> &'static str {
        match self {
            KeyAction::Wallpaper => "Wallpaper",
            KeyAction::Background => "Fondo",
            KeyAction::Black => "Negro",
            KeyAction::Clear => "Quitar",
            KeyAction::Text => "Texto",
            KeyAction::Media => "Foto o video",
        }
    }
}

pub const KEY_ACTIONS: &[(KeyAction, &str)] = &[
    (KeyAction::Text, "Mostrar un texto"),
    (KeyAction::Media, "Mostrar una foto o un video"),
    (KeyAction::Wallpaper, "Mostrar el wallpaper"),
    (KeyAction::Background, "Dejar solo el fondo"),
    (KeyAction::Black, "Poner la pantalla en negro"),
    (KeyAction::Clear, "Quitar lo que está al aire"),
];

pub const MAX_BUTTONS: usize = 16;
pub const MAX_LABEL: usize = 16;
pub const MAX_TEXT: usize = 2000;

const KEY_NAMES: &[(&str, &str)] = &[
    ("Escape", "Esc"),
    ("Insert", "Insert"),
    ("Delete", "Supr"),
    ("Home", "Inicio"),
    ("End", "Fin"),
    ("PageUp", "Re Pág"),
    ("PageDown", "Av Pág"),
    ("Pause", "Pausa"),
];

/// La tecla como se guarda, si puede ser de un botón. F11 es la pantalla completa; las flechas, Enter y
/// Espacio son para navegar, y M y G ya hacen algo en la consola.
pub fn valid_key(key: &str) -> Option<String> {
    let mut chars = key.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        let upper = ch.to_uppercase().to_string();
        return (ch.is_alphanumeric() && upper.chars().count() == 1 && upper != "M" && upper != "G").then_some(upper);
    }
    let is_function = key.strip_prefix('F').and_then(|number| number.parse::<u8>().ok());
    let is_free = is_function.is_some_and(|number| (1..=12).contains(&number) && number != 11 && !key.contains('+'))
        || KEY_NAMES.iter().any(|(name, _)| *name == key);
    is_free.then(|| key.to_string())
}

pub fn default_key_buttons() -> Vec<KeyButton> {
    vec![
        KeyButton::new("Wallpaper", "F8", KeyAction::Wallpaper),
        KeyButton::new("Fondo", "F9", KeyAction::Background),
        KeyButton::new("Negro", "F10", KeyAction::Black),
        KeyButton::new("Quitar", "Escape", KeyAction::Clear),
    ]
}

pub fn key_name(key: &str) -> String {
    KEY_NAMES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, label)| (*label).to_string())
        .unwrap_or_else(|| key.to_string())
}

/// Lo que manda una pantalla al apretar un botón. Qué hace lo resuelve el programa.
pub fn press(index: usize) -> Value {
    json!({ "type": "press-button", "index": index })
}

pub fn pressed_index(action: &Value) -> Option<usize> {
    (action.get("type")? == "press-button").then(|| action.get("index")?.as_u64()?.try_into().ok()).flatten()
}

/// El hash que da nombre al archivo, sacado de su dirección.
pub fn media_hash(url: &str) -> &str {
    url.rsplit('/').next().and_then(|name| name.split('.').next()).unwrap_or("")
}

fn parse_button(item: &Value) -> Option<KeyButton> {
    let action: KeyAction = serde_json::from_value(item.get("action")?.clone()).ok()?;
    let field = |name: &str| item.get(name).and_then(Value::as_str).unwrap_or("");
    let label = js_slice(field("label").trim(), MAX_LABEL);
    let media = Some(field("media")).filter(|hash| hash.len() == 64 && hash.chars().all(|ch| ch.is_ascii_hexdigit()));
    Some(KeyButton {
        label: if label.is_empty() { action.short_name().into() } else { label },
        key: valid_key(field("key")).unwrap_or_default(),
        action,
        text: js_slice(field("text").trim_end(), MAX_TEXT),
        media: media.unwrap_or_default().into(),
    })
}

/// Lo que llega de la consola o de la base se valida. Una tecla repetida o que no se puede usar queda sin
/// asignar ('').
pub fn parse_key_buttons(value: &Value) -> Vec<KeyButton> {
    let Some(list) = value.as_array() else { return default_key_buttons() };
    let mut buttons: Vec<KeyButton> = Vec::new();
    for mut button in list.iter().filter_map(parse_button).take(MAX_BUTTONS) {
        if buttons.iter().any(|other| other.key == button.key) {
            button.key.clear();
        }
        buttons.push(button);
    }
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Action, Slide, SlideMedia, reduce};
    use crate::util::{is_safe_integer, js_number};
    use serde_json::json;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn sin_nada_guardado_quedan_los_botones_de_fabrica() {
        assert_eq!(parse_key_buttons(&Value::Null), default_key_buttons());
        assert_eq!(parse_key_buttons(&json!("basura")), default_key_buttons());
    }

    // Así los guardaba la 2.3.0: al actualizar tienen que quedar iguales.
    #[test]
    fn se_respetan_los_guardados_por_la_version_anterior() {
        let saved = json!([
            {"label": "  Logo  ", "key": "F2", "action": "wallpaper"},
            {"label": "Fondo", "key": "F9", "action": "black"},
            {"label": "Negro", "key": "", "action": "black"},
            {"label": "Quitar", "key": "Escape", "action": "clear"}
        ]);
        let expected = vec![
            KeyButton::new("Logo", "F2", KeyAction::Wallpaper),
            KeyButton::new("Fondo", "F9", KeyAction::Black),
            KeyButton::new("Negro", "", KeyAction::Black),
            KeyButton::new("Quitar", "Escape", KeyAction::Clear),
        ];
        assert_eq!(parse_key_buttons(&saved), expected);
        assert_eq!(parse_key_buttons(&serde_json::to_value(&expected).unwrap()), expected);
    }

    #[test]
    fn se_agregan_y_se_quitan_botones() {
        let buttons = parse_key_buttons(&json!([
            {"label": "Aviso", "key": "b", "action": "text", "text": "Apagá el celular"},
            {"label": "", "key": "F2", "action": "media", "media": HASH},
        ]));
        assert_eq!(buttons.len(), 2);
        assert_eq!((buttons[0].key.as_str(), buttons[0].text.as_str()), ("B", "Apagá el celular"));
        assert_eq!((buttons[1].label.as_str(), buttons[1].media.as_str()), ("Foto o video", HASH));
        assert_eq!(parse_key_buttons(&json!([])), vec![]);
    }

    #[test]
    fn lo_invalido_se_corrige() {
        let buttons = parse_key_buttons(&json!([
            {"label": "", "key": "F11", "action": "background"},
            {"label": "Un nombre larguísimo de botón", "key": "F8", "action": "background"},
            {"label": "Otro", "key": "F8", "action": "black"},
            {"label": "Malo", "key": "F1", "action": "borrar-todo"},
            {"label": "Medio", "key": "F1", "action": "media", "media": "../../secreto"},
            null
        ]));
        assert_eq!(buttons.len(), 4);
        assert_eq!(buttons[0], KeyButton::new("Fondo", "", KeyAction::Background));
        assert_eq!(buttons[1].label.chars().count(), 16);
        assert_eq!(buttons[2].key, "");
        assert_eq!(buttons[3].media, "");
        let many = vec![json!({"label": "x", "key": "", "action": "clear"}); 50];
        assert_eq!(parse_key_buttons(&Value::Array(many)).len(), MAX_BUTTONS);
    }

    #[test]
    fn que_teclas_se_pueden_elegir() {
        for (key, saved) in [("F1", "F1"), ("F12", "F12"), ("a", "A"), ("ñ", "Ñ"), ("7", "7"), ("Pause", "Pause")] {
            assert_eq!(valid_key(key).as_deref(), Some(saved));
        }
        for key in ["", "F11", "F0", "F13", "F+1", "m", "G", "/", " ", "Enter", "Tab", "ArrowLeft", "Shift", "ß"] {
            assert_eq!(valid_key(key), None, "{key}");
        }
    }

    #[test]
    fn cada_boton_sabe_si_esta_al_aire() {
        let text = KeyButton { text: "Hola".into(), ..KeyButton::new("Aviso", "", KeyAction::Text) };
        let media = KeyButton { media: HASH.into(), ..KeyButton::new("Logo", "", KeyAction::Media) };
        let black = KeyButton::new("Negro", "", KeyAction::Black);
        let show = |slide: Slide| reduce(&OnAirState::initial(), Action::ShowSlide { slide });
        let words = show(Slide { body: "Hola".into(), title: String::new(), theme: None, media: None });
        assert!(text.is_on_air(&words) && !media.is_on_air(&words) && !black.is_on_air(&words));
        let covered = reduce(&words, Action::ToggleMode { mode: OverrideMode::Black });
        assert!(!text.is_on_air(&covered) && black.is_on_air(&covered));
        let file = SlideMedia {
            kind: crate::state::MediaKind::Image,
            url: format!("cef-media://media/{HASH}.png"),
            loop_: true,
            thumb: None,
        };
        let photo = show(Slide { body: String::new(), title: "foto".into(), theme: None, media: Some(file) });
        assert!(media.is_on_air(&photo) && !text.is_on_air(&photo));
        assert!(!KeyButton::new("Vacío", "", KeyAction::Media).is_on_air(&photo));
    }

    #[test]
    fn lo_que_manda_una_pantalla_al_apretar() {
        assert_eq!(pressed_index(&press(3)), Some(3));
        assert_eq!(pressed_index(&json!({"type": "clear", "index": 1})), None);
        assert_eq!(pressed_index(&json!({"type": "press-button", "index": -1})), None);
    }

    #[test]
    fn numero_de_javascript() {
        assert_eq!(js_number(Some(&json!("8080"))), 8080.0);
        assert!(js_number(Some(&json!("abc"))).is_nan());
        assert!(is_safe_integer(5.0));
        assert!(!is_safe_integer(5.5));
    }
}
