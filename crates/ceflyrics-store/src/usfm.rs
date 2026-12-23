//! Lector de USFM: se queda con el texto que se proyecta y descarta notas, referencias y títulos.
//! Es estricto a propósito: un marcador desconocido frena la lectura, porque lo que se escapa de
//! acá termina en la pantalla de la iglesia. Port de `src/main/bible/usfm.ts`.

use std::sync::LazyLock;

use regex::Regex;

pub const SKIPPED_LINES: &[&str] = &[
    "id", "ide", "h", "toc1", "toc2", "toc3", "mt", "mt1", "mt2", "mt3", "imt1", "ip", "is1", "ili", "ms1", "mr", "s1",
    "s2", "r", "d", "sp", "qa", "cl", "rem",
];

// Marcadores de párrafo: cortan la línea pero el versículo sigue.
pub const PARAGRAPHS: &[&str] =
    &["p", "m", "b", "nb", "pc", "pmo", "pi1", "mi", "li1", "li2", "q", "q1", "q2", "q3", "qr"];

// Marcadores de carácter: se saca la marca y queda el texto. El de apertura se lleva un espacio;
// el de cierre no, porque ese espacio separa palabras.
pub const CHARACTER: &[&str] = &["w", "add", "nd", "wj", "tl", "bk", "k", "it", "qs", "wh"];

fn re(pattern: &'static str) -> Regex {
    Regex::new(pattern).unwrap()
}

fn strip_inline(text: &str) -> String {
    static WORD: LazyLock<Regex> = LazyLock::new(|| re(r"\\\+?w\s+([^|\\]*)(?:\|[^\\]*)?\\\+?w\*"));
    static OPENING: LazyLock<Regex> = LazyLock::new(|| re(r"\\\+?(?:add|nd|wj|tl|bk|k|it|qs|wh)\s"));
    static CLOSING: LazyLock<Regex> = LazyLock::new(|| re(r"\\\+?(?:add|nd|wj|tl|bk|k|it|qs|wh)\*"));
    static PILCROW: LazyLock<Regex> = LazyLock::new(|| re(r"¶\s*"));
    static SPACES: LazyLock<Regex> = LazyLock::new(|| re(r"\s+"));
    let text = WORD.replace_all(text, "$1");
    let text = OPENING.replace_all(&text, "");
    let text = CLOSING.replace_all(&text, "");
    let text = PILCROW.replace_all(&text, "");
    SPACES.replace_all(text.trim(), " ").trim().to_string()
}

// La RV1909 trae el título del salmo pegado al versículo 1, y el texto arranca en mayúsculas:
// "Salmo de David. JEHOVÁ es mi pastor". El título no se proyecta como parte del versículo.
pub fn strip_psalm_title(text: &str) -> String {
    // El original usa una mirada adelante negativa que Rust regex no tiene; se valida a mano.
    static SHAPE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)^(.*?[a-záéíóúñ].*?[.:;?])\s+((?:[¿¡]?(?:A\s)?[A-ZÁÉÍÓÚÑ]{2,}).*)$").unwrap()
    });
    let Some(captures) = SHAPE.captures(text) else {
        return text.to_string();
    };
    let second = captures.get(2).map(|m| m.as_str()).unwrap_or("");
    let mut chars = second.chars().peekable();
    if matches!(chars.peek(), Some('¿' | '¡')) {
        chars.next();
    }
    let rest: String = chars.collect();
    let rest = if let Some(after_a) = rest.strip_prefix("A ") { after_a } else { rest.as_str() };
    let upper = "ABCDEFGHIJKLMNÑOPQRSTUVWXYZÁÉÍÓÚÑ";
    let lower = "abcdefghijklmnñopqrstuvwxyzáéíóúñ";
    let run = rest.chars().take_while(|ch| upper.contains(*ch)).count();
    let next = rest.chars().nth(run);
    let valid = run >= 3 || (run == 2 && !next.is_some_and(|ch| lower.contains(ch)));
    if valid { second.to_string() } else { text.to_string() }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsfmVerse {
    pub chapter: i64,
    pub verse: i64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UsfmBook {
    pub code: String,
    pub name: String,
    pub verses: Vec<UsfmVerse>,
}

struct CurrentVerse {
    chapter: i64,
    verse: i64,
    parts: Vec<String>,
}

fn flush(current: &mut Option<CurrentVerse>, code: &str, verses: &mut Vec<UsfmVerse>) -> Result<(), String> {
    let Some(verse) = current.take() else {
        return Ok(());
    };
    let text = strip_inline(&verse.parts.join(" "));
    if text.contains('\\') || text.contains('|') {
        return Err(format!("{code} {}:{}: quedó un marcador sin procesar: {text}", verse.chapter, verse.verse));
    }
    verses.push(UsfmVerse { chapter: verse.chapter, verse: verse.verse, text });
    Ok(())
}

pub fn parse_usfm(source: &str) -> Result<UsfmBook, String> {
    static FOOTNOTE: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)\\f\s.*?\\f\*"));
    static CROSSREF: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)\\x\s.*?\\x\*"));
    static LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^\\([a-z]+[0-9]*)(?:\s+(.*))?$"));
    static VERSE: LazyLock<Regex> = LazyLock::new(|| re(r"^([0-9]+)(?:\s+(.*))?$"));

    // Notas al pie y referencias cruzadas pueden abarcar marcadores: se sacan primero.
    let without_bom = source.strip_prefix('\u{feff}').unwrap_or(source);
    let text = FOOTNOTE.replace_all(without_bom, "");
    let text = CROSSREF.replace_all(&text, "");

    let mut code = String::new();
    let mut name = String::new();
    let mut chapter: i64 = 0;
    let mut current: Option<CurrentVerse> = None;
    let mut verses: Vec<UsfmVerse> = Vec::new();

    for raw_line in text.split('\n') {
        let line = raw_line.trim_matches('\r').trim();
        if line.is_empty() {
            continue;
        }
        let Some(captures) = LINE.captures(line) else {
            if let Some(current) = current.as_mut() {
                current.parts.push(line.to_string());
            }
            continue;
        };
        let marker = captures.get(1).map(|m| m.as_str()).unwrap_or("");
        let rest = captures.get(2).map(|m| m.as_str()).unwrap_or("");
        if CHARACTER.contains(&marker) {
            if let Some(current) = current.as_mut() {
                current.parts.push(line.to_string());
            }
            continue;
        }
        if marker == "id" {
            code = rest.chars().take(3).collect();
        }
        if marker == "h" {
            name = rest.trim().to_string();
        }
        if marker == "c" {
            flush(&mut current, &code, &mut verses)?;
            chapter = rest.trim().parse::<i64>().unwrap_or(0);
        } else if marker == "v" {
            flush(&mut current, &code, &mut verses)?;
            let Some(verse) = VERSE.captures(rest) else {
                return Err(format!(
                    "{code} {chapter}: versículo sin número simple: {}",
                    rest.chars().take(40).collect::<String>()
                ));
            };
            let number: i64 = verse.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
            current = Some(CurrentVerse {
                chapter,
                verse: number,
                parts: vec![verse.get(2).map(|m| m.as_str()).unwrap_or("").to_string()],
            });
        } else if PARAGRAPHS.contains(&marker) {
            if !rest.is_empty() {
                if let Some(current) = current.as_mut() {
                    current.parts.push(rest.to_string());
                }
            }
        } else if SKIPPED_LINES.contains(&marker) {
            // Un título entre versículos no corta el versículo anterior, solo se ignora.
        } else {
            return Err(format!("{code} {chapter}: marcador desconocido \\{marker}"));
        }
    }
    flush(&mut current, &code, &mut verses)?;
    Ok(UsfmBook { code, name, verses })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(body: &str) -> String {
        format!("\\id JHN Título\n\\h Juan\n\\toc1 Juan\n\\mt1 Juan\n{body}")
    }

    #[test]
    fn saca_codigo_nombre_y_texto_limpio() {
        let result = parse_usfm(&book(
            "\\c 3\n\\p\n\\v 16 \\w Porque|strong=\"G1063\"\\w* \\w de tal manera|strong=\"G3779\"\\w* \\w amó|strong=\"G25,G3739\"\\w* Dios.",
        ))
        .unwrap();
        assert_eq!(result.code, "JHN");
        assert_eq!(result.name, "Juan");
        assert_eq!(
            result.verses,
            vec![UsfmVerse { chapter: 3, verse: 16, text: "Porque de tal manera amó Dios.".into() }]
        );
    }

    #[test]
    fn descarta_notas_y_referencias() {
        let result =
            parse_usfm(&book("\\c 1\n\\p\n\\v 1 Texto\\f + \\fr 1:1 \\ft Nota \\+w al|strong=\"H1\"\\+w* pie\\f* sigue\\x - \\xo 1:1 \\xt Gen 1:1\\x* fin.")).unwrap();
        assert_eq!(result.verses[0].text, "Texto sigue fin.");
    }

    #[test]
    fn conserva_el_texto_de_los_marcadores_de_caracter() {
        let result = parse_usfm(&book(
            "\\c 1\n\\p\n\\v 1 \\wj \\+w Yo|strong=\"G1\"\\+w* soy\\wj* \\add el\\add* \\nd Señor\\nd*.",
        ))
        .unwrap();
        assert_eq!(result.verses[0].text, "Yo soy el Señor.");
    }

    #[test]
    fn un_versiculo_sigue_en_varias_lineas_poeticas() {
        let result = parse_usfm(&book(
            "\\c 1\n\\q1\n\\v 1 Primera línea\n\\q2 segunda línea\n\\b\n\\qs Selah.\\qs*\n\\v 2 Otra",
        ))
        .unwrap();
        assert_eq!(
            result.verses,
            vec![
                UsfmVerse { chapter: 1, verse: 1, text: "Primera línea segunda línea Selah.".into() },
                UsfmVerse { chapter: 1, verse: 2, text: "Otra".into() }
            ]
        );
    }

    #[test]
    fn los_titulos_de_seccion_y_de_salmo_no_entran() {
        let result = parse_usfm(&book(
            "\\c 3\n\\s1 Título de sección\n\\r (2 Samuel 15)\n\\d Salmo de David\n\\q1\n\\v 1 Oh Jehová\n\\s1 Otro título\n\\q1\n\\v 2 Muchos",
        ))
        .unwrap();
        let texts: Vec<&str> = result.verses.iter().map(|v| v.text.as_str()).collect();
        assert_eq!(texts, ["Oh Jehová", "Muchos"]);
    }

    #[test]
    fn un_marcador_desconocido_frena() {
        let error = parse_usfm(&book("\\c 1\n\\p\n\\v 1 Texto\n\\zzz raro")).unwrap_err();
        assert!(error.contains("marcador desconocido"), "{error}");
        let error = parse_usfm(&book("\\c 1\n\\p\n\\v 1 Texto \\nuevo raro\\nuevo*")).unwrap_err();
        assert!(error.contains("sin procesar"), "{error}");
    }

    #[test]
    fn los_rangos_de_versiculos_frenan() {
        assert!(parse_usfm(&book("\\c 1\n\\p\n\\v 1-2 Texto")).is_err());
    }

    #[test]
    fn saca_la_marca_de_parrafo_de_la_kjv() {
        let result = parse_usfm(&book("\\c 3\n\\p\n\\v 16 ¶ For God so loved")).unwrap();
        assert_eq!(result.verses[0].text, "For God so loved");
    }

    #[test]
    fn separa_el_titulo_del_salmo() {
        assert_eq!(
            strip_psalm_title("Salmo de David. JEHOVÁ es mi pastor; nada me faltará."),
            "JEHOVÁ es mi pastor; nada me faltará."
        );
        assert_eq!(
            strip_psalm_title("Salmo de David. A TI, oh Jehová, levantaré mi alma."),
            "A TI, oh Jehová, levantaré mi alma."
        );
        assert_eq!(
            strip_psalm_title("Salmo de David, cuando huía de Absalom. ¡OH Jehová, cuánto!"),
            "¡OH Jehová, cuánto!"
        );
        for text in ["ALELUYA. Alabad á Jehová, porque es bueno", "BENDICE, alma mía, á Jehová. Jehová, Dios mío"]
        {
            assert_eq!(strip_psalm_title(text), text);
        }
    }
}
