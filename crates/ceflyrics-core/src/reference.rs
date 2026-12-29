//! Intérprete de citas bíblicas en español: "jn 3 16", "Juan 3:16", "1 Co 13:4-7",
//! "primera de Juan 1". Port directo de `src/shared/reference.ts`.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, OnceLock};

use regex::Regex;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::vid::make_vid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    pub book: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapter: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verse: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_chapter: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_verse: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct VidRange {
    pub from: i64,
    pub to: i64,
}

// Nombre y abreviaturas de cada libro, en el orden de vid. Las claves van sin acentos ni espacios.
const BOOKS: &[(&str, &[&str])] = &[
    ("Génesis", &["gn", "gen", "ge"]),
    ("Éxodo", &["ex", "exo", "exod"]),
    ("Levítico", &["lv", "lev"]),
    ("Números", &["nm", "nu", "num"]),
    ("Deuteronomio", &["dt", "deu", "deut"]),
    ("Josué", &["jos"]),
    ("Jueces", &["jue", "jc", "juec"]),
    ("Rut", &["rt", "rut"]),
    ("1 Samuel", &["1s", "1sa", "1sam"]),
    ("2 Samuel", &["2s", "2sa", "2sam"]),
    ("1 Reyes", &["1r", "1re", "1rey"]),
    ("2 Reyes", &["2r", "2re", "2rey"]),
    ("1 Crónicas", &["1cr", "1cro", "1cron"]),
    ("2 Crónicas", &["2cr", "2cro", "2cron"]),
    ("Esdras", &["esd"]),
    ("Nehemías", &["neh", "ne"]),
    ("Ester", &["est"]),
    ("Job", &["jb", "job"]),
    ("Salmos", &["sal", "sl", "ps", "salmo"]),
    ("Proverbios", &["pr", "pro", "prov"]),
    ("Eclesiastés", &["ec", "ecl", "ecle"]),
    ("Cantares", &["cnt", "cant", "ct", "cantar", "cantardeloscantares"]),
    ("Isaías", &["is", "isa"]),
    ("Jeremías", &["jer", "jr"]),
    ("Lamentaciones", &["lm", "lam"]),
    ("Ezequiel", &["ez", "eze", "ezeq"]),
    ("Daniel", &["dn", "dan"]),
    ("Oseas", &["os", "ose"]),
    ("Joel", &["jl", "joe"]),
    ("Amós", &["am", "amo"]),
    ("Abdías", &["abd", "ab"]),
    ("Jonás", &["jon"]),
    ("Miqueas", &["mi", "miq"]),
    ("Nahúm", &["nah", "na"]),
    ("Habacuc", &["hab", "ha"]),
    ("Sofonías", &["sof"]),
    ("Hageo", &["hag"]),
    ("Zacarías", &["zac", "za"]),
    ("Malaquías", &["mal", "ml"]),
    ("Mateo", &["mt", "mat"]),
    ("Marcos", &["mc", "mr", "mar"]),
    ("Lucas", &["lc", "luc"]),
    ("Juan", &["jn", "ju"]),
    ("Hechos", &["hch", "hec", "hech"]),
    ("Romanos", &["ro", "rm", "rom"]),
    ("1 Corintios", &["1co", "1cor"]),
    ("2 Corintios", &["2co", "2cor"]),
    ("Gálatas", &["ga", "gal", "gl"]),
    ("Efesios", &["ef", "efe"]),
    ("Filipenses", &["fil", "flp"]),
    ("Colosenses", &["col"]),
    ("1 Tesalonicenses", &["1ts", "1te", "1tes"]),
    ("2 Tesalonicenses", &["2ts", "2te", "2tes"]),
    ("1 Timoteo", &["1ti", "1tm", "1tim"]),
    ("2 Timoteo", &["2ti", "2tm", "2tim"]),
    ("Tito", &["tit", "tt"]),
    ("Filemón", &["flm", "file"]),
    ("Hebreos", &["heb", "hb"]),
    ("Santiago", &["stg", "sant", "sgo"]),
    ("1 Pedro", &["1p", "1pe", "1ped"]),
    ("2 Pedro", &["2p", "2pe", "2ped"]),
    ("1 Juan", &["1jn", "1ju"]),
    ("2 Juan", &["2jn", "2ju"]),
    ("3 Juan", &["3jn", "3ju"]),
    ("Judas", &["jud", "jds"]),
    ("Apocalipsis", &["ap", "apo", "apoc", "rev"]),
];

// Libros de un solo capítulo: "Judas 3" es el versículo 3.
fn is_single_chapter(book: u8) -> bool {
    matches!(book, 31 | 57 | 63 | 64 | 65)
}

/// Sin acentos y en minúsculas, para comparar.
pub fn fold(text: &str) -> String {
    text.nfd().filter(|ch| !matches!(*ch as u32, 0x0300..=0x036f)).collect::<String>().to_lowercase()
}

fn compact(text: &str) -> String {
    fold(text).chars().filter(|ch| !crate::util::is_js_whitespace(*ch)).collect()
}

struct BookIndex {
    exact: HashMap<String, u8>,
    prefixes: Vec<(String, u8)>,
}

fn book_index() -> &'static BookIndex {
    static INDEX: OnceLock<BookIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut exact: HashMap<String, u8> = HashMap::new();
        let mut prefixes: Vec<(String, u8)> = Vec::new();
        for (index, (name, abbreviations)) in BOOKS.iter().enumerate() {
            let book = (index + 1) as u8;
            let keys = std::iter::once(compact(name)).chain(abbreviations.iter().map(|key| key.to_string()));
            for key in keys {
                if let Some(&owner) = exact.get(&key) {
                    assert_eq!(owner, book, "La abreviatura \"{key}\" está en dos libros");
                }
                exact.insert(key.clone(), book);
                prefixes.push((key, book));
            }
        }
        BookIndex { exact, prefixes }
    })
}

pub fn book_name(book: u8) -> &'static str {
    if book == 0 {
        return "";
    }
    BOOKS.get(book as usize - 1).map(|(name, _)| *name).unwrap_or("")
}

// Una abreviatura conocida gana; si no, sirve cualquier comienzo de nombre que no sea ambiguo.
fn resolve_book(text: &str) -> Option<u8> {
    let key = compact(text);
    if key.is_empty() {
        return None;
    }
    let index = book_index();
    if let Some(&exact) = index.exact.get(&key) {
        return Some(exact);
    }
    let mut matches: HashSet<u8> = HashSet::new();
    for (candidate, book) in &index.prefixes {
        if candidate.starts_with(&key) {
            matches.insert(*book);
        }
    }
    if matches.len() == 1 { matches.into_iter().next() } else { None }
}

fn ordinal_patterns() -> &'static [(Regex, &'static str)] {
    static PATTERNS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
        vec![
            (
                Regex::new(r"^(?:primera|primer|primero|1ra|1era|1er|1a|i)\s+(?:de\s+|carta\s+(?:de\s+)?(?:san\s+)?)?")
                    .unwrap(),
                "1 ",
            ),
            (Regex::new(r"^(?:segunda|segundo|2da|2a|ii)\s+(?:de\s+|carta\s+(?:de\s+)?(?:san\s+)?)?").unwrap(), "2 "),
            (
                Regex::new(r"^(?:tercera|tercero|3ra|3era|3a|iii)\s+(?:de\s+|carta\s+(?:de\s+)?(?:san\s+)?)?").unwrap(),
                "3 ",
            ),
            (Regex::new(r"^([123])\s+de\s+").unwrap(), "$1 "),
        ]
    });
    &PATTERNS
}

fn whitespace_re() -> &'static Regex {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
    &RE
}

fn normalize(input: &str) -> String {
    let folded = fold(input);
    // `.replace(/[–—]/g, '-')` y `.replace(/(?<=[a-z])\./g, ' ')` en una sola pasada.
    let mut replaced = String::with_capacity(folded.len());
    let mut previous: Option<char> = None;
    for ch in folded.chars() {
        match ch {
            '–' | '—' => replaced.push('-'),
            '.' if previous.is_some_and(|p| p.is_ascii_lowercase()) => replaced.push(' '),
            _ => replaced.push(ch),
        }
        previous = Some(ch);
    }
    let mut text = whitespace_re().replace_all(replaced.trim(), " ").into_owned();

    // "san juan" / "s juan" / "evangelio segun san marcos" → se quita el prefijo.
    static SAN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:evangelio\s+(?:segun|de)\s+)?(?:san|s)\s+([a-z])").unwrap());
    text = SAN.replace(&text, "$1").into_owned();
    static EVANGELIO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^evangelio\s+(?:segun|de)\s+").unwrap());
    text = EVANGELIO.replace(&text, "").into_owned();

    for (pattern, replacement) in ordinal_patterns() {
        text = pattern.replace(&text, *replacement).into_owned();
    }
    // JS: `text.replace(/\s+(?:al|a)\s+(?=\d)/, '-')` (sin flag g: solo la primera).
    static AL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+(?:al|a)\s+([0-9])").unwrap());
    text = AL.replace(&text, "-$1").into_owned();
    text
}

fn place_re() -> &'static Regex {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(\d+)(?:\s*[:,.\s]\s*(\d+))?(?:\s*-\s*(\d+)(?:\s*[:,.]\s*(\d+))?)?\z").unwrap());
    &RE
}

fn is_valid(place: &Reference, chapter: i64, verse: i64) -> bool {
    if chapter < 1 || verse < 1 {
        return false;
    }
    if let Some(end_chapter) = place.end_chapter {
        if end_chapter < chapter {
            return false;
        }
    }
    if let Some(end_verse) = place.end_verse {
        if place.end_chapter.unwrap_or(chapter) == chapter && end_verse < verse {
            return false;
        }
    }
    true
}

fn parse_place(text: &str, single_chapter: bool) -> Option<Reference> {
    let captures = place_re().captures(text)?;
    let number = |index: usize| -> Option<i64> { captures.get(index).and_then(|m| m.as_str().parse().ok()) };
    let first = number(1)?;
    let second = number(2);
    let third = number(3);
    let fourth = number(4);

    let mut place = Reference { book: 0, chapter: None, verse: None, end_chapter: None, end_verse: None };
    let mut chapter;
    let mut verse;
    if single_chapter && second.is_none() {
        chapter = 1;
        verse = first;
        place.end_verse = third;
    } else {
        chapter = first;
        verse = 1;
        if let Some(second) = second {
            place.verse = Some(second);
            verse = second;
        }
        if let Some(fourth) = fourth {
            place.end_chapter = third;
            place.end_verse = Some(fourth);
        } else if let Some(third) = third {
            if second.is_some() {
                place.end_verse = Some(third);
            } else {
                place.end_chapter = Some(third);
            }
        }
    }
    place.chapter = Some(chapter);
    if single_chapter && second.is_none() {
        place.verse = Some(verse);
    }
    // `isValid` usa los valores por defecto (capítulo 1, versículo 1) cuando faltan.
    let effective_chapter = place.chapter.unwrap_or(1);
    let effective_verse = place.verse.unwrap_or(1);
    if !is_valid(&place, effective_chapter, effective_verse) {
        return None;
    }
    // Silenciar asignaciones sin uso: los valores ya quedaron en `place`.
    chapter = effective_chapter;
    verse = effective_verse;
    let _ = (chapter, verse);
    Some(place)
}

pub fn parse_reference(input: &str) -> Option<Reference> {
    static SHAPE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([123]\s*)?([a-zñ]+(?:\s+[a-zñ]+)*)\s*(\d.*)?$").unwrap());
    let normalized = normalize(input);
    let captures = SHAPE.captures(&normalized)?;
    let prefix = captures.get(1).map(|m| m.as_str()).unwrap_or("");
    let words = captures.get(2).map(|m| m.as_str()).unwrap_or("");
    let book = resolve_book(&format!("{prefix}{words}"))?;
    let rest = captures.get(3).map(|m| m.as_str());
    match rest {
        None => Some(Reference { book, chapter: None, verse: None, end_chapter: None, end_verse: None }),
        Some(rest) => {
            let mut place = parse_place(rest.trim(), is_single_chapter(book))?;
            place.book = book;
            Some(place)
        }
    }
}

// Rango de vid para buscar en la base. Sin versículo final se llega al fin del capítulo.
pub fn reference_range(reference: &Reference) -> VidRange {
    let book = reference.book as i64;
    let Some(chapter) = reference.chapter else {
        return VidRange { from: make_vid(book, 1, 1), to: make_vid(book, 999, 999) };
    };
    let last_verse = reference.end_verse.unwrap_or(match reference.end_chapter {
        Some(_) => 999,
        None => reference.verse.unwrap_or(999),
    });
    VidRange {
        from: make_vid(book, chapter, reference.verse.unwrap_or(1)),
        to: make_vid(book, reference.end_chapter.unwrap_or(chapter), last_verse),
    }
}

pub fn format_reference(reference: &Reference) -> String {
    let name = book_name(reference.book);
    let Some(chapter) = reference.chapter else {
        return name.to_string();
    };
    let mut text = format!("{name} {chapter}");
    if let Some(verse) = reference.verse {
        text.push_str(&format!(":{verse}"));
    }
    if let Some(end_chapter) = reference.end_chapter {
        if end_chapter != chapter {
            text.push_str(&format!("-{end_chapter}"));
            if let Some(end_verse) = reference.end_verse {
                text.push_str(&format!(":{end_verse}"));
            }
            return text;
        }
    }
    if let Some(end_verse) = reference.end_verse {
        text.push_str(&format!("-{end_verse}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(
        book: u8,
        chapter: Option<i64>,
        verse: Option<i64>,
        end_chapter: Option<i64>,
        end_verse: Option<i64>,
    ) -> Reference {
        Reference { book, chapter, verse, end_chapter, end_verse }
    }

    #[test]
    fn ejemplos_de_la_especificacion() {
        assert_eq!(parse_reference("jn 3 16"), Some(r(43, Some(3), Some(16), None, None)));
        assert_eq!(parse_reference("Juan 3:16"), Some(r(43, Some(3), Some(16), None, None)));
        assert_eq!(parse_reference("1 Co 13:4-7"), Some(r(46, Some(13), Some(4), None, Some(7))));
    }

    #[test]
    fn formas_de_escribir_el_lugar() {
        let cases: &[(&str, Reference)] = &[
            ("juan 3,16", r(43, Some(3), Some(16), None, None)),
            ("juan 3.16", r(43, Some(3), Some(16), None, None)),
            ("Juan 3", r(43, Some(3), None, None, None)),
            ("Juan", r(43, None, None, None, None)),
            ("  JUAN   3 :  16 ", r(43, Some(3), Some(16), None, None)),
            ("romanos 8:28-30", r(45, Some(8), Some(28), None, Some(30))),
            ("romanos 8:28 al 30", r(45, Some(8), Some(28), None, Some(30))),
            ("romanos 8:28 a 30", r(45, Some(8), Some(28), None, Some(30))),
            ("romanos 8:28–30", r(45, Some(8), Some(28), None, Some(30))),
            ("mt 5:3-6:2", r(40, Some(5), Some(3), Some(6), Some(2))),
            ("salmos 1-3", r(19, Some(1), None, Some(3), None)),
            ("Génesis 1:1", r(1, Some(1), Some(1), None, None)),
            ("genesis 1 1", r(1, Some(1), Some(1), None, None)),
            ("Gn. 1:1", r(1, Some(1), Some(1), None, None)),
            ("1 Co. 13", r(46, Some(13), None, None, None)),
            ("ÉXODO 20", r(2, Some(20), None, None, None)),
            ("1co 13", r(46, Some(13), None, None, None)),
            ("2cr 7 14", r(14, Some(7), Some(14), None, None)),
            ("1 juan 1 9", r(62, Some(1), Some(9), None, None)),
            ("1 de juan 1:9", r(62, Some(1), Some(9), None, None)),
            ("primera de juan 1", r(62, Some(1), None, None, None)),
            ("Primera carta de San Juan 4:8", r(62, Some(4), Some(8), None, None)),
            ("1ra corintios 13", r(46, Some(13), None, None, None)),
            ("segunda timoteo 3:16", r(55, Some(3), Some(16), None, None)),
            ("2da pedro 1", r(61, Some(1), None, None, None)),
            ("I samuel 17", r(9, Some(17), None, None, None)),
            ("ii reyes 2", r(12, Some(2), None, None, None)),
            ("3 juan 4", r(64, Some(1), Some(4), None, None)),
            ("job 1", r(18, Some(1), None, None, None)),
            ("jos 1", r(6, Some(1), None, None, None)),
            ("jon 1", r(32, Some(1), None, None, None)),
            ("jue 1", r(7, Some(1), None, None, None)),
            ("jud 3", r(65, Some(1), Some(3), None, None)),
            ("fil 4:13", r(50, Some(4), Some(13), None, None)),
            ("flm 6", r(57, Some(1), Some(6), None, None)),
            ("filemon 6", r(57, Some(1), Some(6), None, None)),
            ("mi 5", r(33, Some(5), None, None, None)),
            ("mal 3", r(39, Some(3), None, None, None)),
            ("mt 5", r(40, Some(5), None, None, None)),
            ("mr 1", r(41, Some(1), None, None, None)),
            ("ez 37", r(26, Some(37), None, None, None)),
            ("esd 1", r(15, Some(1), None, None, None)),
            ("est 1", r(17, Some(1), None, None, None)),
            ("salmo 23", r(19, Some(23), None, None, None)),
            ("sal 23:1", r(19, Some(23), Some(1), None, None)),
            ("cantar de los cantares 2:1", r(22, Some(2), Some(1), None, None)),
            ("cantares 2", r(22, Some(2), None, None, None)),
            ("san juan 3:16", r(43, Some(3), Some(16), None, None)),
            ("san mateo 5", r(40, Some(5), None, None, None)),
            ("evangelio de lucas 2", r(42, Some(2), None, None, None)),
            ("evangelio segun san marcos 1", r(41, Some(1), None, None, None)),
            ("apocalipsis 22:21", r(66, Some(22), Some(21), None, None)),
            ("ap 1", r(66, Some(1), None, None, None)),
            ("apoc", r(66, None, None, None, None)),
            ("deuter", r(5, None, None, None, None)),
            ("lament 3", r(25, Some(3), None, None, None)),
            ("abdias 3", r(31, Some(1), Some(3), None, None)),
            ("judas 24-25", r(65, Some(1), Some(24), None, Some(25))),
            ("judas 1:3", r(65, Some(1), Some(3), None, None)),
        ];
        for (input, expected) in cases {
            assert_eq!(parse_reference(input).as_ref(), Some(expected), "entrada: {input}");
        }
    }

    #[test]
    fn rechaza_lo_invalido() {
        for input in [
            "",
            "   ",
            "3:16",
            "1 3 16",
            "libro inexistente 3",
            "j 3",
            "juan 0",
            "juan 3:0",
            "juan 3:18-16",
            "juan 5-3",
            "juan 3:16:20",
            "juan abc",
            "4 juan 1",
        ] {
            assert_eq!(parse_reference(input), None, "entrada: {input}");
        }
    }

    #[test]
    fn rango_en_la_base() {
        let range = |text: &str| reference_range(&parse_reference(text).unwrap());
        assert_eq!(range("juan 3:16"), VidRange { from: 43_003_016, to: 43_003_016 });
        assert_eq!(range("1 co 13:4-7"), VidRange { from: 46_013_004, to: 46_013_007 });
        assert_eq!(range("juan 3"), VidRange { from: 43_003_001, to: 43_003_999 });
        assert_eq!(range("mt 5:3-6:2"), VidRange { from: 40_005_003, to: 40_006_002 });
        assert_eq!(range("salmos 1-3"), VidRange { from: 19_001_001, to: 19_003_999 });
        assert_eq!(range("juan"), VidRange { from: 43_001_001, to: 43_999_999 });
        assert_eq!(range("judas 3"), VidRange { from: 65_001_003, to: 65_001_003 });
    }

    #[test]
    fn escribe_la_referencia() {
        let cases = [
            ("jn 3 16", "Juan 3:16"),
            ("1 co 13:4-7", "1 Corintios 13:4-7"),
            ("mt 5:3-6:2", "Mateo 5:3-6:2"),
            ("salmos 1-3", "Salmos 1-3"),
            ("sal 23", "Salmos 23"),
            ("apoc", "Apocalipsis"),
        ];
        for (input, expected) in cases {
            assert_eq!(format_reference(&parse_reference(input).unwrap()), expected, "entrada: {input}");
        }
    }

    #[test]
    fn todos_los_libros_se_entienden_por_su_nombre() {
        for book in 1..=66u8 {
            let parsed = parse_reference(&format!("{} 1", book_name(book)));
            assert_eq!(parsed.map(|reference| reference.book), Some(book), "libro {book}");
        }
    }
}
