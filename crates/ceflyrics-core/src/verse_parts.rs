//! Divide una cita larga en dos diapositivas cerca del centro, priorizando un corte natural.
//! Port de `src/shared/verse-parts.ts`, contando índices como JavaScript (UTF-16).

use crate::util::is_js_whitespace;

const LONG_VERSE_CHARS: usize = 360;

fn unit_char(unit: u16) -> Option<char> {
    char::from_u32(unit as u32)
}

pub fn verse_parts(text: &str) -> Vec<String> {
    let clean = text
        .trim()
        .split(|ch: char| is_js_whitespace(ch))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let units: Vec<u16> = clean.encode_utf16().collect();
    if units.len() <= LONG_VERSE_CHARS {
        return vec![clean];
    }
    let middle = units.len() / 2;
    let min = middle.saturating_sub(120).max(1);
    let max = (middle + 120).min(units.len() - 1);

    let mut natural: Vec<usize> = Vec::new();
    for index in 0..units.len().saturating_sub(1) {
        let ch = unit_char(units[index]);
        if matches!(ch, Some(';' | ':' | ',' | '.' | '!' | '?'))
            && unit_char(units[index + 1]).is_some_and(is_js_whitespace)
        {
            natural.push(index + 1);
        }
    }
    natural.retain(|index| *index >= min && *index <= max);

    let breaks: Vec<usize> = if !natural.is_empty() {
        natural
    } else {
        (0..units.len())
            .filter(|index| unit_char(units[*index]).is_some_and(is_js_whitespace))
            .filter(|index| *index >= min && *index <= max)
            .collect()
    };
    let distance = |index: usize| (index as isize - middle as isize).unsigned_abs();
    let mut split = middle;
    let mut best = usize::MAX;
    for index in &breaks {
        let d = distance(*index);
        // JS `sort` es estable: ante empate gana el primero.
        if d < best {
            best = d;
            split = *index;
        }
    }
    let first = String::from_utf16_lossy(&units[..split]).trim().to_string();
    let second = String::from_utf16_lossy(&units[split..]).trim().to_string();
    vec![format!("{first} (...)"), format!("(...) {second}")]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_cita_corta_queda_igual() {
        assert_eq!(verse_parts("  En   el principio  "), vec!["En el principio"]);
    }

    #[test]
    fn una_cita_larga_se_parte_cerca_del_centro_por_un_corte_natural() {
        let text = "Palabra ".repeat(60);
        let parts = verse_parts(&text);
        assert_eq!(parts.len(), 2);
        assert!(parts[0].ends_with("(...)"));
        assert!(parts[1].starts_with("(...)"));
        assert!(parts[0].len() > 120);
    }
}
