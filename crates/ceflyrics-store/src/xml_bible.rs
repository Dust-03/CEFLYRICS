//! Biblias en XML. Hay varios formatos en uso y la extensión no dice cuál es, así que se mira el
//! contenido: Zefania (XMLBIBLE), OSIS, Beblia (book, chapter, verse) y OpenSong (b, c, v).
//! Port de `src/main/bible/xml.ts`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use regex::Regex;

use crate::song_import::decode_xml;

// Los patrones se arman con los nombres de etiqueta de cada formato. Compilar un Regex es caro en
// una compilación de depuración y esto se llama una vez por capítulo y por versículo: se cachean.
fn cached(pattern: &str) -> Option<Regex> {
    static CACHE: LazyLock<Mutex<HashMap<String, Regex>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut cache = CACHE.lock().ok()?;
    if let Some(regex) = cache.get(pattern) {
        return Some(regex.clone());
    }
    let regex = Regex::new(pattern).ok()?;
    cache.insert(pattern.to_string(), regex.clone());
    Some(regex)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlVerse {
    pub chapter: i64,
    pub verse: i64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlBook {
    pub number: i64,
    pub name: String,
    pub verses: Vec<XmlVerse>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct XmlBible {
    pub books: Vec<XmlBook>,
    pub skipped: Vec<String>,
}

const OSIS_BOOKS: [&str; 66] = [
    "Gen", "Exod", "Lev", "Num", "Deut", "Josh", "Judg", "Ruth", "1Sam", "2Sam", "1Kgs", "2Kgs", "1Chr", "2Chr",
    "Ezra", "Neh", "Esth", "Job", "Ps", "Prov", "Eccl", "Song", "Isa", "Jer", "Lam", "Ezek", "Dan", "Hos", "Joel",
    "Amos", "Obad", "Jonah", "Mic", "Nah", "Hab", "Zeph", "Hag", "Zech", "Mal", "Matt", "Mark", "Luke", "John", "Acts",
    "Rom", "1Cor", "2Cor", "Gal", "Eph", "Phil", "Col", "1Thess", "2Thess", "1Tim", "2Tim", "Titus", "Phlm", "Heb",
    "Jas", "1Pet", "2Pet", "1John", "2John", "3John", "Jude", "Rev",
];

struct Shape {
    book: &'static str,
    chapter: &'static str,
    verse: &'static str,
    book_number: Option<&'static str>,
    book_name: &'static str,
    chapter_number: &'static str,
    verse_number: &'static str,
}

const SHAPES: [Shape; 3] = [
    Shape {
        book: "BIBLEBOOK",
        chapter: "CHAPTER",
        verse: "VERS",
        book_number: Some("bnumber"),
        book_name: "bname",
        chapter_number: "cnumber",
        verse_number: "vnumber",
    },
    Shape {
        book: "book",
        chapter: "chapter",
        verse: "verse",
        book_number: Some("number"),
        book_name: "name",
        chapter_number: "number",
        verse_number: "number",
    },
    Shape {
        book: "b",
        chapter: "c",
        verse: "v",
        book_number: None,
        book_name: "n",
        chapter_number: "n",
        verse_number: "n",
    },
];

fn attribute(tag: &str, name: &str) -> Option<String> {
    let pattern = format!(r#"(?i)\b{name}\s*=\s*["']([^"']*)["']"#);
    let regex = cached(&pattern)?;
    regex.captures(tag).and_then(|captures| captures.get(1).map(|m| m.as_str().to_string()))
}

fn elements(xml: &str, tag: &str) -> Vec<(String, String)> {
    let pattern = format!(r"(?is)<{tag}\b([^>]*)>([\s\S]*?)</{tag}>");
    let Some(regex) = cached(&pattern) else {
        return Vec::new();
    };
    regex
        .captures_iter(xml)
        .map(|captures| {
            (
                captures.get(1).map(|m| m.as_str().to_string()).unwrap_or_default(),
                captures.get(2).map(|m| m.as_str().to_string()).unwrap_or_default(),
            )
        })
        .collect()
}

// Las notas no se proyectan; las marcas de estilo se sacan y queda su texto.
fn clean_verse(xml: &str) -> String {
    static BR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>").unwrap());
    static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
    let mut text = xml.to_string();
    // El original usa una referencia hacia atrás (`</\1>`); se hace una etiqueta por vez.
    for tag in ["note", "title", "rdg", "reference"] {
        let pattern = format!(r"(?is)<{tag}\b[^>]*>[\s\S]*?</{tag}>");
        if let Some(regex) = cached(&pattern) {
            text = regex.replace_all(&text, "").into_owned();
        }
    }
    let text = BR.replace_all(&text, " ");
    let text = TAGS.replace_all(&text, "");
    let decoded = decode_xml(&text);
    SPACES.replace_all(decoded.trim(), " ").trim().to_string()
}

// Number(texto) de JavaScript para los atributos numéricos.
fn number_value(text: Option<&str>) -> Option<f64> {
    let text = text?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(0.0);
    }
    trimmed.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn integer_value(text: Option<&str>) -> Option<i64> {
    let value = number_value(text)?;
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 { Some(value as i64) } else { None }
}

// parseInt(texto, 10): lee el entero del principio e ignora lo que sigue.
fn parse_int_prefix(text: Option<&str>) -> Option<i64> {
    let text = text?.trim_start();
    let mut end = 0;
    let mut chars = text.char_indices().peekable();
    if let Some((_, sign)) = chars.peek() {
        if *sign == '-' || *sign == '+' {
            end = 1;
            chars.next();
        }
    }
    let mut any = false;
    for (index, ch) in chars {
        if ch.is_ascii_digit() {
            any = true;
            end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    if !any {
        return None;
    }
    text[..end].parse::<i64>().ok()
}

fn parse_shape(xml: &str, shape: &Shape, name_of: &dyn Fn(i64) -> String) -> XmlBible {
    let found = elements(xml, shape.book);
    let total = found.len();
    let mut books = Vec::new();
    let mut skipped = Vec::new();
    for (index, (attributes, body)) in found.iter().enumerate() {
        let declared = shape.book_number.and_then(|name| integer_value(attribute(attributes, name).as_deref()));
        // Sin número, lo único que ordena los libros es su posición, y eso vale solo con los 66.
        let number = match declared {
            Some(number) => Some(number),
            None if total == 66 => Some(index as i64 + 1),
            None => None,
        };
        let name = attribute(attributes, shape.book_name).map(|name| name.trim().to_string());
        let Some(number) = number.filter(|number| (1..=66).contains(number)) else {
            skipped.push(name.filter(|name| !name.is_empty()).unwrap_or_else(|| format!("libro {}", index + 1)));
            continue;
        };
        let mut verses: Vec<XmlVerse> = Vec::new();
        for (chapter_attributes, chapter_body) in elements(body, shape.chapter) {
            let chapter_number = parse_int_prefix(attribute(&chapter_attributes, shape.chapter_number).as_deref());
            for (verse_attributes, verse_body) in elements(&chapter_body, shape.verse) {
                let verse_number = parse_int_prefix(attribute(&verse_attributes, shape.verse_number).as_deref());
                let text = clean_verse(&verse_body);
                if let (Some(chapter), Some(verse)) = (chapter_number, verse_number) {
                    if chapter > 0 && verse > 0 && !text.is_empty() {
                        verses.push(XmlVerse { chapter, verse, text });
                    }
                }
            }
        }
        if !verses.is_empty() {
            let display = name.filter(|name| !name.is_empty()).unwrap_or_else(|| name_of(number));
            books.push(XmlBook { number, name: decode_xml(&display), verses });
        }
    }
    XmlBible { books, skipped }
}

fn parse_osis(xml: &str, name_of: &dyn Fn(i64) -> String) -> XmlBible {
    static OPENING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)<verse\b[^>]*\bosisID\s*=\s*["']([^.\s"']+)\.(\d+)\.(\d+)[^"']*["'][^>]*>"#).unwrap()
    });
    static BOUNDARY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<verse\b|</verse>").unwrap());
    static SID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bsID\s*=").unwrap());
    let mut books: Vec<XmlBook> = Vec::new();
    let mut positions: HashMap<i64, usize> = HashMap::new();
    let mut skipped: Vec<String> = Vec::new();
    for captures in OPENING.captures_iter(xml) {
        let whole = captures.get(0).unwrap();
        let tag = whole.as_str();
        if tag.ends_with("/>") && !SID.is_match(tag) {
            continue;
        }
        let code = captures.get(1).map(|m| m.as_str()).unwrap_or("");
        let chapter: i64 = captures.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        let verse: i64 = captures.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        let Some(index) = OSIS_BOOKS.iter().position(|book| *book == code) else {
            if !skipped.iter().any(|item| item == code) {
                skipped.push(code.to_string());
            }
            continue;
        };
        let start = whole.end();
        let next = BOUNDARY.find(&xml[start..]).map(|found| start + found.start());
        let end = next.unwrap_or(xml.len());
        let text = clean_verse(&xml[start..end]);
        if text.is_empty() {
            continue;
        }
        let number = index as i64 + 1;
        let position = *positions.entry(number).or_insert_with(|| {
            books.push(XmlBook { number, name: name_of(number), verses: Vec::new() });
            books.len() - 1
        });
        books[position].verses.push(XmlVerse { chapter, verse, text });
    }
    XmlBible { books, skipped }
}

pub fn parse_bible_xml(xml: &str, name_of: &dyn Fn(i64) -> String) -> Result<XmlBible, String> {
    if !xml.trim_start().starts_with('<') {
        return Err("no es un archivo XML".into());
    }
    static OSIS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<osis\b").unwrap());
    if OSIS.is_match(xml) {
        return Ok(parse_osis(xml, name_of));
    }
    for shape in &SHAPES {
        let result = parse_shape(xml, shape, name_of);
        if !result.books.is_empty() {
            return Ok(result);
        }
    }
    Err("no se reconoce este formato de Biblia".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name_of(number: i64) -> String {
        format!("Libro {number}")
    }

    #[test]
    fn lee_zefania_sin_notas_y_con_nombres_del_archivo() {
        let xml = r#"<?xml version="1.0"?><XMLBIBLE biblename="Prueba">
      <BIBLEBOOK bnumber="43" bname="Juan"><CHAPTER cnumber="3">
        <VERS vnumber="16">Porque de tal <STYLE css="x">manera</STYLE> amó<NOTE>una nota</NOTE> &amp; más</VERS>
      </CHAPTER></BIBLEBOOK></XMLBIBLE>"#;
        let result = parse_bible_xml(xml, &name_of).unwrap();
        assert_eq!(
            result,
            XmlBible {
                books: vec![XmlBook {
                    number: 43,
                    name: "Juan".into(),
                    verses: vec![XmlVerse { chapter: 3, verse: 16, text: "Porque de tal manera amó & más".into() }]
                }],
                skipped: vec![]
            }
        );
    }

    #[test]
    fn lee_book_chapter_verse_y_usa_los_nombres_de_fabrica_si_faltan() {
        let xml = r#"<bible><testament name="Old"><book number="1"><chapter number="1">
      <verse number="1">En el principio</verse><verse number="2">La tierra</verse>
    </chapter></book></testament></bible>"#;
        let result = parse_bible_xml(xml, &name_of).unwrap();
        assert_eq!(result.books[0].name, "Libro 1");
        assert_eq!(result.books[0].verses.iter().map(|v| v.verse).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn lee_opensong_que_ordena_los_libros_por_posicion() {
        let book = |name: &str| format!(r#"<b n="{name}"><c n="1"><v n="1">Texto de {name}</v></c></b>"#);
        let xml = format!("<bible>{}</bible>", (1..=66).map(|index| book(&format!("L{index}"))).collect::<String>());
        let result = parse_bible_xml(&xml, &name_of).unwrap();
        assert_eq!(result.books.len(), 66);
        assert_eq!(result.books[42].number, 43);
        assert_eq!(result.books[42].name, "L43");
    }

    #[test]
    fn con_menos_de_66_libros_sin_numero_no_adivina() {
        let xml = r#"<bible><b n="Génesis"><c n="1"><v n="1">Algo</v></c></b></bible>"#;
        assert!(parse_bible_xml(xml, &name_of).unwrap_err().contains("no se reconoce"));
    }

    #[test]
    fn lee_osis_con_versiculos_como_elementos_y_como_marcas() {
        let elementos = r#"<osis><verse osisID="John.3.16">Porque de tal manera</verse></osis>"#;
        assert_eq!(parse_bible_xml(elementos, &name_of).unwrap().books[0].number, 43);
        let marcas = r#"<osis><chapter osisID="Gen.1"><verse sID="Gen.1.1" osisID="Gen.1.1"/>En el principio<note>x</note>
      <verse eID="Gen.1.1"/><verse sID="Gen.1.2" osisID="Gen.1.2"/>Y la tierra<verse eID="Gen.1.2"/></chapter></osis>"#;
        let result = parse_bible_xml(marcas, &name_of).unwrap();
        assert_eq!(
            result.books[0].verses,
            vec![
                XmlVerse { chapter: 1, verse: 1, text: "En el principio".into() },
                XmlVerse { chapter: 1, verse: 2, text: "Y la tierra".into() }
            ]
        );
    }

    #[test]
    fn avisa_los_libros_que_no_maneja_y_sigue_con_los_demas() {
        let xml = r#"<XMLBIBLE><BIBLEBOOK bnumber="70" bname="Tobías"><CHAPTER cnumber="1"><VERS vnumber="1">A</VERS></CHAPTER></BIBLEBOOK>
      <BIBLEBOOK bnumber="1" bname="Génesis"><CHAPTER cnumber="1"><VERS vnumber="1">B</VERS></CHAPTER></BIBLEBOOK></XMLBIBLE>"#;
        let result = parse_bible_xml(xml, &name_of).unwrap();
        assert_eq!(result.books.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Génesis"]);
        assert_eq!(result.skipped, ["Tobías"]);
    }

    #[test]
    fn rechaza_lo_que_no_es_xml_o_no_conoce() {
        assert!(parse_bible_xml("SQLite format 3", &name_of).unwrap_err().contains("no es un archivo XML"));
        assert!(parse_bible_xml("<raro><cosa/></raro>", &name_of).unwrap_err().contains("no se reconoce"));
    }
}
