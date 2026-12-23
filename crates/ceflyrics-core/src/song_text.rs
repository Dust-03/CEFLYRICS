//! Formato para escribir o pegar una letra: una línea en blanco separa cada diapositiva. Un bloque
//! puede empezar con una etiqueta ("Coro", "[Verso 2]"). Las líneas con // solo se ven en el retorno.
//! Port de `src/shared/song-text.ts`.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongSlide {
    pub label: String,
    pub text: String,
    pub return_notes: String,
}

fn label_re() -> &'static Regex {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^\[?\s*(coro|estribillo|verso|estrofa|puente|pre-?\s?coro|intro|final|v|c|p|b)\s*([0-9]*)\s*\]?\s*:?\s*\z")
            .unwrap()
    });
    &RE
}

fn short_label(word: &str, number: &str) -> String {
    let lower = word.to_lowercase();
    if lower.starts_with("coro") || lower == "estribillo" || lower == "c" {
        return format!("C{number}");
    }
    if lower == "puente" || lower == "p" || lower == "b" {
        return format!("P{number}");
    }
    if lower.starts_with("pre") {
        return format!("PC{number}");
    }
    if lower == "intro" {
        return format!("I{number}");
    }
    if lower == "final" {
        return format!("F{number}");
    }
    format!("V{number}")
}

fn long_label(code: &str) -> Option<&'static str> {
    match code {
        "C" => Some("Coro"),
        "P" => Some("Puente"),
        "PC" => Some("Precoro"),
        "I" => Some("Intro"),
        "F" => Some("Final"),
        "V" => Some("Verso"),
        _ => None,
    }
}

pub fn label_name(label: &str) -> String {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([A-Z]+)([0-9]*)$").unwrap());
    let Some(captures) = RE.captures(label) else {
        return label.to_string();
    };
    let code = captures.get(1).map(|m| m.as_str()).unwrap_or("");
    let number = captures.get(2).map(|m| m.as_str()).unwrap_or("");
    let name = long_label(code).unwrap_or(code);
    if number.is_empty() { name.to_string() } else { format!("{name} {number}") }
}

pub fn parse_song_text(input: &str) -> Vec<SongSlide> {
    static BLANK_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n\s*\n").unwrap());
    let cleaned = input.replace('\r', "");
    let mut slides = Vec::new();
    let mut verse: i64 = 0;
    for block in BLANK_LINE.split(&cleaned) {
        let mut lines: Vec<&str> = block.split('\n').map(str::trim).filter(|line| !line.is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        let mut label_match: Option<(String, String)> = None;
        if let Some(captures) = label_re().captures(lines[0]) {
            let word = captures.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
            let number = captures.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
            label_match = Some((word, number));
            lines.remove(0);
        }
        let notes: Vec<String> =
            lines.iter().filter(|line| line.starts_with("//")).map(|line| line[2..].trim().to_string()).collect();
        let text = lines.iter().filter(|line| !line.starts_with("//")).copied().collect::<Vec<_>>().join("\n");
        if text.is_empty() {
            continue;
        }
        let mut label = label_match.as_ref().map(|(word, number)| short_label(word, number)).unwrap_or_default();
        if label.is_empty() || label == "V" {
            label = match label_match.as_ref().map(|(_, number)| number.as_str()) {
                Some(number) if !number.is_empty() => format!("V{number}"),
                _ => {
                    verse += 1;
                    format!("V{verse}")
                }
            };
        } else if let Some(rest) = label.strip_prefix('V') {
            verse = rest.parse().unwrap_or(0);
        }
        slides.push(SongSlide { label, text, return_notes: notes.join("\n") });
    }
    slides
}

pub fn to_song_text(slides: &[SongSlide]) -> String {
    slides
        .iter()
        .map(|slide| {
            let notes = if slide.return_notes.is_empty() {
                String::new()
            } else {
                let lines =
                    slide.return_notes.split('\n').map(|line| format!("// {line}")).collect::<Vec<_>>().join("\n");
                format!("\n{lines}")
            };
            format!("{}\n{}{}", label_name(&slide.label), slide.text, notes)
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LYRICS: &str = "Primera estrofa\nsegunda línea\n\nCoro\nEl coro\n// entra la batería\n\n[Verso 2]\nOtra estrofa\n\nPuente:\nEl puente";

    fn slide(label: &str, text: &str, return_notes: &str) -> SongSlide {
        SongSlide { label: label.into(), text: text.into(), return_notes: return_notes.into() }
    }

    #[test]
    fn la_letra_se_separa_en_diapositivas_con_etiqueta() {
        assert_eq!(
            parse_song_text(LYRICS),
            vec![
                slide("V1", "Primera estrofa\nsegunda línea", ""),
                slide("C", "El coro", "entra la batería"),
                slide("V2", "Otra estrofa", ""),
                slide("P", "El puente", ""),
            ]
        );
    }

    #[test]
    fn sin_etiquetas_numera_los_versos_y_acepta_crlf() {
        let labels: Vec<String> =
            parse_song_text("Uno\r\n\r\nDos\r\n\r\n\r\nTres").into_iter().map(|s| s.label).collect();
        assert_eq!(labels, ["V1", "V2", "V3"]);
        assert_eq!(parse_song_text("   \n\n"), vec![]);
    }

    #[test]
    fn una_linea_que_solo_se_parece_a_una_etiqueta_sigue_siendo_letra() {
        let slides = parse_song_text("Coro de ángeles canta");
        assert_eq!(slides.len(), 1);
        assert_eq!(slides[0].label, "V1");
        assert_eq!(slides[0].text, "Coro de ángeles canta");
    }

    #[test]
    fn la_letra_va_y_vuelve_del_editor_sin_perder_nada() {
        let slides = parse_song_text(LYRICS);
        assert_eq!(parse_song_text(&to_song_text(&slides)), slides);
        assert_eq!(label_name("V2"), "Verso 2");
        assert_eq!(label_name("C"), "Coro");
    }
}
