//! Grupos de libros de la Biblia. `id` es también el sufijo de la variable de color en el tema.
//! Port de `src/shared/bible-groups.ts`.

pub struct BookGroup {
    pub id: &'static str,
    pub name: &'static str,
    pub from: u8,
    pub to: u8,
}

pub const BOOK_GROUPS: &[BookGroup] = &[
    BookGroup { id: "pentateuco", name: "Pentateuco", from: 1, to: 5 },
    BookGroup { id: "historicos", name: "Históricos", from: 6, to: 17 },
    BookGroup { id: "poeticos", name: "Poéticos", from: 18, to: 22 },
    BookGroup { id: "mayores", name: "Profetas mayores", from: 23, to: 27 },
    BookGroup { id: "menores", name: "Profetas menores", from: 28, to: 39 },
    BookGroup { id: "evangelios", name: "Evangelios y Hechos", from: 40, to: 44 },
    BookGroup { id: "paulinas", name: "Cartas de Pablo", from: 45, to: 57 },
    BookGroup { id: "generales", name: "Cartas generales y Apocalipsis", from: 58, to: 66 },
];

pub struct Testament {
    pub name: &'static str,
    pub from: u8,
    pub to: u8,
}

pub const TESTAMENTS: &[Testament] = &[
    Testament { name: "Antiguo Testamento", from: 1, to: 39 },
    Testament { name: "Nuevo Testamento", from: 40, to: 66 },
];

pub fn book_group(book: u8) -> &'static BookGroup {
    BOOK_GROUPS.iter().find(|group| book >= group.from && book <= group.to).unwrap_or(&BOOK_GROUPS[0])
}

// Abreviaturas de la Biblia de la iglesia, en el orden de vid: "Gn", "1 S", "Flm".
// El espacio después del número es duro para que "1 S" no se corte en dos renglones.
const ABBREVIATIONS_RAW: &str = "Gn Éx Lv Nm Dt Jos Jue Rt 1_S 2_S 1_R 2_R 1_Cr 2_Cr Esd Neh Est Job Sal Pr Ec Cnt Is Jer Lm Ez Dn Os Jl Am Abd Jon Miq Nah Hab Sof Hag Zac Mal Mt Mc Lc Jn Hch Ro 1_Co 2_Co Gl Ef Fil Col 1_Ts 2_Ts 1_Ti 2_Ti Tit Flm Heb Stg 1_P 2_P 1_Jn 2_Jn 3_Jn Jud Ap";

pub fn book_short_name(book: u8) -> String {
    if book == 0 {
        return String::new();
    }
    match ABBREVIATIONS_RAW.split(' ').nth(book as usize - 1) {
        Some(abbreviation) => abbreviation.replacen('_', "\u{a0}", 1),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grupos_y_abreviaturas() {
        assert_eq!(book_group(43).id, "evangelios");
        assert_eq!(book_group(0).id, "pentateuco");
        assert_eq!(book_short_name(1), "Gn");
        assert_eq!(book_short_name(62), "1\u{a0}Jn");
        assert_eq!(book_short_name(66), "Ap");
        assert_eq!(ABBREVIATIONS_RAW.split(' ').count(), 66);
    }
}
