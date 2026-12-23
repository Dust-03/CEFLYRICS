//! Estilos propios en SQLite y estilos de fábrica ocultables. Port de `src/main/themes.ts`.

use std::collections::HashSet;

use ceflyrics_core::theme::{Theme, ThemeEntry, default_theme, factory_themes, parse_theme};
use ceflyrics_core::util::js_slice;
use rusqlite::{Connection, params};
use serde_json::{Value, json};

pub use ceflyrics_core::api::{ThemeAssignment, ThemeInput};

use crate::settings::{read_setting_value, write_setting};
use crate::{Result, StoreError};

const ASSIGNMENT_KEY: &str = "themes.assignment";
// Los de fábrica viven en el código: borrarlos es esconderlos.
const HIDDEN_KEY: &str = "themes.hidden";

fn default_assignment() -> ThemeAssignment {
    let id = factory_themes()[0].id.clone();
    ThemeAssignment { song: id.clone(), bible: id }
}

pub struct ThemeService<'a> {
    db: &'a Connection,
}

impl<'a> ThemeService<'a> {
    pub fn new(db: &'a Connection) -> Self {
        Self { db }
    }

    pub fn list(&self) -> Result<Vec<ThemeEntry>> {
        let mut statement = self.db.prepare("SELECT id, name, definition_json FROM themes ORDER BY id")?;
        let rows: Vec<(i64, String, String)> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut entries: Vec<ThemeEntry> = rows
            .into_iter()
            .map(|(id, name, definition_json)| -> Result<ThemeEntry> {
                let value: Value = serde_json::from_str(&definition_json)?;
                Ok(ThemeEntry {
                    id: id.to_string(),
                    name,
                    factory: false,
                    theme: parse_theme(&value).unwrap_or_else(default_theme),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let hidden = self.hidden()?;
        let mut result: Vec<ThemeEntry> =
            factory_themes().iter().filter(|entry| !hidden.contains(&entry.id)).cloned().collect();
        result.append(&mut entries);
        Ok(result)
    }

    fn hidden(&self) -> Result<HashSet<String>> {
        match read_setting_value(self.db, HIDDEN_KEY)? {
            Some(Value::Array(items)) => Ok(items.into_iter().filter_map(|v| v.as_str().map(String::from)).collect()),
            _ => Ok(HashSet::new()),
        }
    }

    pub fn save(&self, input: &ThemeInput) -> Result<String> {
        let parsed: Theme =
            parse_theme(&input.theme).ok_or_else(|| StoreError::Message("El estilo no es válido".into()))?;
        let clean_name = js_slice(input.name.trim(), 60);
        if clean_name.is_empty() {
            return Err(StoreError::Message("Falta el nombre del estilo".into()));
        }
        let definition = serde_json::to_string(&parsed)?;
        let id_text = id_string(input.id.as_ref());
        if let Some(id_text) = id_text.filter(|id| !id.is_empty()) {
            let id: i64 = id_text
                .parse()
                .map_err(|_| StoreError::Message("El identificador del estilo no es un número".into()))?;
            self.db.execute(
                "UPDATE themes SET name = ?1, definition_json = ?2 WHERE id = ?3",
                params![clean_name, definition, id],
            )?;
            return Ok(id_text);
        }
        self.db
            .execute("INSERT INTO themes (name, definition_json) VALUES (?1, ?2)", params![clean_name, definition])?;
        Ok(self.db.last_insert_rowid().to_string())
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        if factory_themes().iter().any(|entry| entry.id == id) {
            let mut hidden: Vec<String> = self.hidden()?.into_iter().collect();
            if !hidden.iter().any(|entry| entry == id) {
                hidden.push(id.to_string());
            }
            write_setting(self.db, HIDDEN_KEY, &json!(hidden))?;
        } else {
            let numeric: i64 =
                id.parse().map_err(|_| StoreError::Message("El identificador del estilo no es un número".into()))?;
            self.db.execute("DELETE FROM themes WHERE id = ?1", params![numeric])?;
        }
        // Lo que usaba el estilo borrado pasa al primero que quede; sin ninguno, sale el de base.
        let fallback = self.list()?.first().map(|entry| entry.id.clone()).unwrap_or_default();
        let assignment = self.assignment()?;
        self.assign(&ThemeAssignment {
            song: if assignment.song == id { fallback.clone() } else { assignment.song },
            bible: if assignment.bible == id { fallback } else { assignment.bible },
        })
    }

    pub fn assignment(&self) -> Result<ThemeAssignment> {
        let defaults = default_assignment();
        match read_setting_value(self.db, ASSIGNMENT_KEY)? {
            Some(Value::Object(map)) => Ok(ThemeAssignment {
                song: map.get("song").and_then(Value::as_str).map(String::from).unwrap_or(defaults.song),
                bible: map.get("bible").and_then(Value::as_str).map(String::from).unwrap_or(defaults.bible),
            }),
            _ => Ok(defaults),
        }
    }

    pub fn assign(&self, assignment: &ThemeAssignment) -> Result<()> {
        write_setting(self.db, ASSIGNMENT_KEY, &json!({ "song": assignment.song, "bible": assignment.bible }))
    }
}

fn id_string(id: Option<&Value>) -> Option<String> {
    match id? {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::open_in_memory;

    fn theme_json(font: &str) -> Value {
        let mut theme = serde_json::to_value(default_theme()).unwrap();
        theme["font"] = json!(font);
        theme
    }

    #[test]
    fn los_estilos_propios_se_guardan_y_al_borrarlos_vuelve_el_de_fabrica() {
        let db = open_in_memory().unwrap();
        let themes = ThemeService::new(&db);
        assert_eq!(themes.list().unwrap().len(), factory_themes().len());

        let id = themes.save(&ThemeInput { id: None, name: "Mío".into(), theme: theme_json("lora") }).unwrap();
        themes.assign(&ThemeAssignment { song: id.clone(), bible: factory_themes()[1].id.clone() }).unwrap();
        assert_eq!(
            themes.assignment().unwrap(),
            ThemeAssignment { song: id.clone(), bible: factory_themes()[1].id.clone() }
        );
        let listed = themes.list().unwrap();
        let own = listed.last().unwrap();
        assert_eq!(own.name, "Mío");
        assert!(!own.factory);
        assert_eq!(own.theme.font, "lora");

        themes.remove(&id).unwrap();
        let assignment = themes.assignment().unwrap();
        assert_eq!(assignment.song, factory_themes()[0].id);
        assert_eq!(assignment.bible, factory_themes()[1].id);
        assert!(themes.save(&ThemeInput { id: None, name: " ".into(), theme: theme_json("system") }).is_err());
    }

    #[test]
    fn se_pueden_borrar_todos_los_estilos_y_crear_otro() {
        let db = open_in_memory().unwrap();
        let themes = ThemeService::new(&db);
        themes
            .assign(&ThemeAssignment { song: factory_themes()[0].id.clone(), bible: factory_themes()[1].id.clone() })
            .unwrap();
        themes.remove(&factory_themes()[0].id).unwrap();
        assert!(!themes.list().unwrap().iter().any(|entry| entry.id == factory_themes()[0].id));
        assert_eq!(themes.assignment().unwrap().song, factory_themes()[1].id);

        for entry in themes.list().unwrap() {
            themes.remove(&entry.id).unwrap();
        }
        assert!(themes.list().unwrap().is_empty());
        assert_eq!(themes.assignment().unwrap(), ThemeAssignment { song: String::new(), bible: String::new() });

        let id = themes.save(&ThemeInput { id: None, name: "Desde cero".into(), theme: theme_json("system") }).unwrap();
        let listed = themes.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, id);
        assert_eq!(listed[0].name, "Desde cero");
    }
}
