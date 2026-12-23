//! Ayudas para reproducir el comportamiento de JavaScript donde difiere de Rust
//! (recortar por unidades UTF-16, verdad "de JavaScript", conversión a número).

use serde_json::Value;

/// Equivale a `String.prototype.slice(0, max)` de JavaScript: cuenta unidades UTF-16.
/// Si el corte cae en medio de un par sustituto, el sustituto se reemplaza por U+FFFD.
pub fn js_slice(text: &str, max: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(max).collect();
    String::from_utf16_lossy(&units)
}

/// `String.prototype.length`: cantidad de unidades UTF-16.
pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `!!value` de JavaScript sobre un valor JSON.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().map(|value| value != 0.0).unwrap_or(false),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `\s` de JavaScript (incluye U+FEFF, que `char::is_whitespace` no incluye).
pub fn is_js_whitespace(ch: char) -> bool {
    ch.is_whitespace() || ch == '\u{feff}'
}

/// `Number(value)` de JavaScript, con lo suficiente para los datos que llegan por IPC.
pub fn js_number(value: Option<&Value>) -> f64 {
    match value {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(value)) => {
            if *value {
                1.0
            } else {
                0.0
            }
        }
        Some(Value::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(text)) => {
            let text = text.trim_matches(is_js_whitespace);
            if text.is_empty() {
                return 0.0;
            }
            match text {
                "Infinity" | "+Infinity" => return f64::INFINITY,
                "-Infinity" => return f64::NEG_INFINITY,
                _ => {}
            }
            let (sign, digits) = match text.strip_prefix('-') {
                Some(rest) => (-1.0, rest),
                None => (1.0, text.strip_prefix('+').unwrap_or(text)),
            };
            let radix = if let Some(hex) = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
                Some((16, hex))
            } else if let Some(bin) = digits.strip_prefix("0b").or_else(|| digits.strip_prefix("0B")) {
                Some((2, bin))
            } else if let Some(oct) = digits.strip_prefix("0o").or_else(|| digits.strip_prefix("0O")) {
                Some((8, oct))
            } else {
                None
            };
            if let Some((radix, body)) = radix {
                return i128::from_str_radix(body, radix).map(|value| sign * value as f64).unwrap_or(f64::NAN);
            }
            text.parse::<f64>().unwrap_or(f64::NAN)
        }
        Some(Value::Array(items)) => {
            // ToPrimitive de un array: join(',') y luego a número. Cubrimos los casos usuales.
            if items.is_empty() {
                return 0.0;
            }
            if items.len() == 1 {
                return js_number(Some(&items[0]));
            }
            f64::NAN
        }
        Some(Value::Object(_)) => f64::NAN,
    }
}

/// `Number.isSafeInteger`.
pub fn is_safe_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0
}
