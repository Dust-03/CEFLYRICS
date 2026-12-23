//! Botones de salida de la columna "Al aire": cada uno con su nombre, su tecla y lo que hace.
//! Port de `src/shared/keys.ts`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::Action;
use crate::util::js_slice;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyAction {
    Wallpaper,
    Background,
    Black,
    Clear,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyButton {
    pub label: String,
    pub key: String,
    pub action: KeyAction,
}

pub const KEY_ACTIONS: &[(KeyAction, &str)] = &[
    (KeyAction::Wallpaper, "Mostrar el wallpaper"),
    (KeyAction::Background, "Dejar solo el fondo"),
    (KeyAction::Black, "Poner la pantalla en negro"),
    (KeyAction::Clear, "Quitar lo que está al aire"),
];

// F11 queda para pantalla completa; letras y flechas, para escribir y navegar.
const KEY_NAMES: &[(&str, &str)] = &[
    ("Escape", "Esc"),
    ("Insert", "Insert"),
    ("Home", "Inicio"),
    ("End", "Fin"),
    ("PageUp", "Re Pág"),
    ("PageDown", "Av Pág"),
    ("Pause", "Pausa"),
];

pub fn free_keys() -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = vec!["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F12"];
    keys.extend(KEY_NAMES.iter().map(|(key, _)| *key));
    keys
}

pub fn default_key_buttons() -> Vec<KeyButton> {
    vec![
        KeyButton { label: "Wallpaper".into(), key: "F8".into(), action: KeyAction::Wallpaper },
        KeyButton { label: "Fondo".into(), key: "F9".into(), action: KeyAction::Background },
        KeyButton { label: "Negro".into(), key: "F10".into(), action: KeyAction::Black },
        KeyButton { label: "Quitar".into(), key: "Escape".into(), action: KeyAction::Clear },
    ]
}

pub const MAX_LABEL: usize = 16;

pub fn key_name(key: &str) -> String {
    KEY_NAMES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, label)| (*label).to_string())
        .unwrap_or_else(|| key.to_string())
}

pub fn key_action_to_action(action: KeyAction) -> Action {
    match action {
        KeyAction::Clear => Action::Clear,
        KeyAction::Wallpaper => Action::ToggleMode { mode: crate::state::OverrideMode::Wallpaper },
        KeyAction::Background => Action::ToggleMode { mode: crate::state::OverrideMode::Background },
        KeyAction::Black => Action::ToggleMode { mode: crate::state::OverrideMode::Black },
    }
}

fn parse_action(value: Option<&Value>) -> Option<KeyAction> {
    match value?.as_str()? {
        "wallpaper" => Some(KeyAction::Wallpaper),
        "background" => Some(KeyAction::Background),
        "black" => Some(KeyAction::Black),
        "clear" => Some(KeyAction::Clear),
        _ => None,
    }
}

// Lo que llega del renderer o de la base se valida: siempre quedan cuatro botones usables.
// Una tecla repetida o desconocida queda sin asignar ('').
pub fn parse_key_buttons(value: &Value) -> Vec<KeyButton> {
    let defaults = default_key_buttons();
    let list = value.as_array();
    let free = free_keys();
    let mut used: Vec<String> = Vec::new();
    let mut buttons = Vec::with_capacity(defaults.len());
    for (index, fallback) in defaults.iter().enumerate() {
        // JS: `const item = list[index] ?? fallback` — si falta o es null, el botón entero es el de fábrica.
        let fallback_value;
        let item = match list.and_then(|items| items.get(index)) {
            Some(item) if !item.is_null() => item,
            _ => {
                fallback_value = serde_json::to_value(fallback).unwrap();
                &fallback_value
            }
        };
        let object = item.as_object();
        let field = |key: &str| object.and_then(|object| object.get(key));
        let label = match field("label").and_then(Value::as_str) {
            Some(label) => js_slice(label.trim(), MAX_LABEL),
            None => String::new(),
        };
        let action = parse_action(field("action")).unwrap_or(fallback.action);
        let mut key = match field("key").and_then(Value::as_str) {
            Some(key) if free.contains(&key) => key.to_string(),
            _ => String::new(),
        };
        if used.contains(&key) {
            key.clear();
        }
        if !key.is_empty() {
            used.push(key.clone());
        }
        buttons.push(KeyButton { label: if label.is_empty() { fallback.label.clone() } else { label }, key, action });
    }
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::{is_safe_integer, js_number};
    use serde_json::json;

    #[test]
    fn sin_nada_guardado_quedan_los_botones_de_fabrica() {
        assert_eq!(parse_key_buttons(&Value::Null), default_key_buttons());
        assert_eq!(parse_key_buttons(&json!("basura")), default_key_buttons());
    }

    #[test]
    fn se_respetan_nombre_tecla_y_accion_elegidos() {
        let buttons = parse_key_buttons(&json!([
            {"label": "  Logo  ", "key": "F2", "action": "wallpaper"},
            {"label": "Fondo", "key": "F9", "action": "black"},
            {"label": "Negro", "key": "", "action": "black"},
            {"label": "Quitar", "key": "Escape", "action": "clear"}
        ]));
        assert_eq!(buttons[0], KeyButton { label: "Logo".into(), key: "F2".into(), action: KeyAction::Wallpaper });
        assert_eq!(buttons[1].action, KeyAction::Black);
        assert_eq!(buttons[2].key, "");
    }

    #[test]
    fn lo_invalido_se_corrige_sin_perder_los_cuatro_botones() {
        let buttons = parse_key_buttons(&json!([
            {"label": "", "key": "F11", "action": "borrar-todo"},
            {"label": "Un nombre larguísimo de botón", "key": "F8", "action": "background"},
            {"label": "Otro", "key": "F8", "action": "black"}
        ]));
        assert_eq!(buttons.len(), 4);
        assert_eq!(buttons[0], KeyButton { label: "Wallpaper".into(), key: "".into(), action: KeyAction::Wallpaper });
        assert_eq!(buttons[1].label.chars().count(), 16);
        assert_eq!(buttons[2].key, "");
        assert_eq!(buttons[3], default_key_buttons()[3]);
    }

    #[test]
    fn cada_accion_se_traduce_a_lo_que_entiende_el_estado() {
        assert_eq!(key_action_to_action(KeyAction::Clear), Action::Clear);
        assert_eq!(
            key_action_to_action(KeyAction::Black),
            Action::ToggleMode { mode: crate::state::OverrideMode::Black }
        );
    }

    #[test]
    fn numero_de_javascript() {
        assert_eq!(js_number(Some(&json!("8080"))), 8080.0);
        assert!(js_number(Some(&json!("abc"))).is_nan());
        assert!(is_safe_integer(5.0));
        assert!(!is_safe_integer(5.5));
    }
}
