//! Estilos de lo proyectado: fuente, colores y fondo. Viajan con cada diapositiva.
//! Port de `src/shared/theme.ts`.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::util::{js_slice, truthy, utf16_len};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Background {
    Css {
        value: String,
    },
    Image {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thumb: Option<String>,
    },
    Video {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thumb: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub font: String,
    pub color: String,
    pub outline_color: Option<String>,
    pub title_color: String,
    pub scale: f64,
    pub uppercase: bool,
    pub shadow: bool,
    pub background: Background,
    /// Grosor de la letra: 400 normal, 600 seminegrita, 700 negrita.
    pub weight: u32,
    pub italic: bool,
    pub line_height: f64,
    /// Grosor del contorno, en fracción del tamaño de la letra.
    pub outline_width: f64,
    /// Margen libre en cada borde, en fracción de la pantalla.
    pub margin: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeEntry {
    pub id: String,
    pub name: String,
    pub theme: Theme,
    pub factory: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Font {
    pub id: &'static str,
    pub name: &'static str,
    pub css: &'static str,
}

// Fuentes libres (OFL) incluidas en el programa: se ven igual en cualquier equipo.
pub const FONTS: &[Font] = &[
    Font { id: "system", name: "Del sistema", css: "system-ui, 'Segoe UI', sans-serif" },
    Font { id: "inter", name: "Inter", css: "'Inter', sans-serif" },
    Font { id: "montserrat", name: "Montserrat", css: "'Montserrat', sans-serif" },
    Font { id: "oswald", name: "Oswald", css: "'Oswald', sans-serif" },
    Font { id: "lora", name: "Lora", css: "'Lora', serif" },
    Font { id: "playfair", name: "Playfair Display", css: "'Playfair Display', serif" },
    Font { id: "merriweather", name: "Merriweather", css: "'Merriweather', serif" },
];

pub fn font_css(id: &str) -> &'static str {
    FONTS.iter().find(|font| font.id == id).map(|font| font.css).unwrap_or(FONTS[0].css)
}

pub const WEIGHTS: &[(u32, &str)] = &[(400, "Normal"), (600, "Seminegrita"), (700, "Negrita")];

pub struct NamedBackground {
    pub name: &'static str,
    pub value: &'static str,
}

pub const BACKGROUNDS: &[NamedBackground] = &[
    NamedBackground { name: "Noche", value: "radial-gradient(circle at 50% 40%, #1b2440, #05070d 75%)" },
    NamedBackground { name: "Amanecer", value: "linear-gradient(160deg, #2b1b4d, #a2415f 60%, #f0a04b)" },
    NamedBackground { name: "Bosque", value: "linear-gradient(160deg, #0d2a22, #16543f 70%, #2f7d5b)" },
    NamedBackground { name: "Mar", value: "linear-gradient(160deg, #06263f, #0d5c7a 70%, #2aa3a8)" },
    NamedBackground { name: "Vino", value: "linear-gradient(160deg, #24060f, #5e1230 70%, #8e2547)" },
    NamedBackground { name: "Negro", value: "#000000" },
    NamedBackground { name: "Blanco", value: "#f6f4ef" },
];

pub fn default_theme() -> Theme {
    Theme {
        font: "system".into(),
        color: "#ffffff".into(),
        outline_color: None,
        title_color: "#f2b544".into(),
        scale: 1.0,
        uppercase: false,
        shadow: true,
        background: Background::Css { value: BACKGROUNDS[0].value.into() },
        weight: 600,
        italic: false,
        line_height: 1.25,
        outline_width: 0.045,
        margin: 0.05,
    }
}

fn factory_theme(name: &str, font: &str, background: usize) -> ThemeEntry {
    let mut theme = default_theme();
    theme.font = font.into();
    theme.background = Background::Css { value: BACKGROUNDS[background].value.into() };
    ThemeEntry { id: format!("fabrica-{}", name.to_lowercase()), name: name.into(), theme, factory: true }
}

pub fn factory_themes() -> &'static [ThemeEntry] {
    static THEMES: LazyLock<Vec<ThemeEntry>> = LazyLock::new(|| {
        let mut themes = vec![
            factory_theme("Noche", "system", 0),
            factory_theme("Amanecer", "montserrat", 1),
            factory_theme("Bosque", "lora", 2),
            factory_theme("Mar", "inter", 3),
            factory_theme("Vino", "playfair", 4),
            factory_theme("Negro", "oswald", 5),
            factory_theme("Claro", "merriweather", 6),
        ];
        themes[1].theme.title_color = "#ffe3b0".into();
        themes[2].theme.title_color = "#bfe8c9".into();
        themes[3].theme.title_color = "#bdeef0".into();
        themes[4].theme.title_color = "#f2c6d3".into();
        themes[5].theme.uppercase = true;
        themes[5].theme.title_color = "#cccccc".into();
        themes[6].theme.color = "#1c2433".into();
        themes[6].theme.title_color = "#8a5a12".into();
        themes[6].theme.shadow = false;
        themes[6].theme.weight = 700;
        themes
    });
    &THEMES
}

fn hex_color(value: &Value) -> Option<String> {
    static HEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#[0-9a-fA-F]{6}$").unwrap());
    let text = value.as_str()?;
    if HEX.is_match(text) { Some(text.to_string()) } else { None }
}

fn parse_background(input: &Value) -> Option<Background> {
    let object = input.as_object()?;
    let kind = object.get("kind")?.as_str()?;
    if kind == "css" {
        let value = object.get("value")?.as_str()?;
        // JS: value.length <= 300 && !/url\s*\(/i.test(value)
        static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)url\s*\(").unwrap());
        if utf16_len(value) <= 300 && !URL.is_match(value) {
            return Some(Background::Css { value: value.to_string() });
        }
        return None;
    }
    if kind == "image" || kind == "video" {
        let url = object.get("url")?.as_str()?;
        if !url.starts_with("cef-media://") {
            return None;
        }
        let url = js_slice(url, 200);
        let thumb = object
            .get("thumb")
            .and_then(Value::as_str)
            .filter(|thumb| thumb.starts_with("cef-media://"))
            .map(|thumb| js_slice(thumb, 200));
        return Some(if kind == "image" { Background::Image { url, thumb } } else { Background::Video { url, thumb } });
    }
    None
}

fn clamp_number(input: Option<&Value>, min: f64, max: f64, fallback: f64) -> f64 {
    match input.and_then(Value::as_f64) {
        Some(value) if value.is_finite() => value.min(max).max(min),
        _ => fallback,
    }
}

/// Valida lo que llega por IPC con las mismas reglas que `parseTheme` del original.
pub fn parse_theme(input: &Value) -> Option<Theme> {
    let object = input.as_object()?;
    let background = parse_background(object.get("background")?)?;
    let font = object.get("font")?.as_str()?;
    if !FONTS.iter().any(|item| item.id == font) {
        return None;
    }
    let color = hex_color(object.get("color")?)?;
    let title_color = hex_color(object.get("titleColor")?)?;
    let outline_color = match object.get("outlineColor") {
        None | Some(Value::Null) => None,
        Some(value) => Some(hex_color(value)?),
    };
    let scale = object.get("scale")?.as_f64()?;
    if !scale.is_finite() {
        return None;
    }
    let weight = object
        .get("weight")
        .and_then(Value::as_f64)
        .and_then(|value| WEIGHTS.iter().find(|(weight, _)| *weight as f64 == value).map(|(w, _)| *w))
        .unwrap_or(600);
    Some(Theme {
        font: font.to_string(),
        color,
        outline_color,
        title_color,
        scale: scale.min(2.0).max(0.5),
        uppercase: object.get("uppercase").map(truthy).unwrap_or(false),
        shadow: object.get("shadow").map(truthy).unwrap_or(false),
        background,
        weight,
        italic: object.get("italic").is_some_and(|value| value == &Value::Bool(true)),
        line_height: clamp_number(object.get("lineHeight"), 0.9, 2.0, 1.25),
        outline_width: clamp_number(object.get("outlineWidth"), 0.01, 0.15, 0.045),
        margin: clamp_number(object.get("margin"), 0.0, 0.2, 0.05),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn los_estilos_de_fabrica_son_validos() {
        assert_eq!(factory_themes().len(), 7);
        for entry in factory_themes() {
            let value = serde_json::to_value(&entry.theme).unwrap();
            assert_eq!(parse_theme(&value).as_ref(), Some(&entry.theme), "estilo {}", entry.name);
        }
    }

    #[test]
    fn rechaza_estilos_invalidos() {
        let base = serde_json::to_value(default_theme()).unwrap();
        let with = |key: &str, value: Value| {
            let mut object = base.as_object().unwrap().clone();
            object.insert(key.into(), value);
            parse_theme(&Value::Object(object))
        };
        assert!(with("font", json!("comic")).is_none());
        assert!(with("color", json!("red; background: url(x)")).is_none());
        assert!(with("background", json!({"kind": "css", "value": "url(http://x/y.png)"})).is_none());
        assert!(with("background", json!({"kind": "image", "url": "file:///c:/secreto.png"})).is_none());
        assert_eq!(with("scale", json!(99)).unwrap().scale, 2.0);
        assert_eq!(with("margin", json!(0.9)).unwrap().margin, 0.2);
        let mut object = base.as_object().unwrap().clone();
        object.remove("margin");
        assert_eq!(parse_theme(&Value::Object(object)).unwrap().margin, 0.05);
    }
}
