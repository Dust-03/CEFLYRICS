//! Identificador de versículo: un entero BBCCCVVV (libro, capítulo, versículo).
//! Juan 3:16 es 43003016. Ordenar por vid ordena la Biblia.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerseRef {
    pub book: i64,
    pub chapter: i64,
    pub verse: i64,
}

pub fn make_vid(book: i64, chapter: i64, verse: i64) -> i64 {
    book * 1_000_000 + chapter * 1_000 + verse
}

pub fn parse_vid(vid: i64) -> VerseRef {
    VerseRef {
        book: vid.div_euclid(1_000_000),
        chapter: vid.rem_euclid(1_000_000).div_euclid(1_000),
        verse: vid.rem_euclid(1_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn juan_3_16_es_43003016() {
        assert_eq!(make_vid(43, 3, 16), 43_003_016);
        assert_eq!(parse_vid(43_003_016), VerseRef { book: 43, chapter: 3, verse: 16 });
    }

    #[test]
    fn ida_y_vuelta() {
        for (book, chapter, verse) in [(1, 1, 1), (66, 22, 21), (19, 119, 176)] {
            assert_eq!(parse_vid(make_vid(book, chapter, verse)), VerseRef { book, chapter, verse });
        }
    }
}
