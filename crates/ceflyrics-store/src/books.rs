//! Códigos USFM de los 66 libros, en el orden protestante: el número de libro es el de vid.
//! Port de `src/main/bible/books.ts`.

pub const BOOK_CODES: [&str; 66] = [
    "GEN", "EXO", "LEV", "NUM", "DEU", "JOS", "JDG", "RUT", "1SA", "2SA", "1KI", "2KI", "1CH", "2CH", "EZR", "NEH",
    "EST", "JOB", "PSA", "PRO", "ECC", "SNG", "ISA", "JER", "LAM", "EZK", "DAN", "HOS", "JOL", "AMO", "OBA", "JON",
    "MIC", "NAM", "HAB", "ZEP", "HAG", "ZEC", "MAL", "MAT", "MRK", "LUK", "JHN", "ACT", "ROM", "1CO", "2CO", "GAL",
    "EPH", "PHP", "COL", "1TH", "2TH", "1TI", "2TI", "TIT", "PHM", "HEB", "JAS", "1PE", "2PE", "1JN", "2JN", "3JN",
    "JUD", "REV",
];

pub fn book_number(code: &str) -> Option<usize> {
    BOOK_CODES.iter().position(|candidate| *candidate == code).map(|index| index + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numera_los_libros_en_el_orden_protestante() {
        assert_eq!(book_number("GEN"), Some(1));
        assert_eq!(book_number("MAL"), Some(39));
        assert_eq!(book_number("MAT"), Some(40));
        assert_eq!(book_number("JHN"), Some(43));
        assert_eq!(book_number("REV"), Some(66));
        assert_eq!(book_number("TOB"), None);
    }
}
