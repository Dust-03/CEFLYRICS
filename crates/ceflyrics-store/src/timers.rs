//! Temporizadores guardados en SQLite. Port de `src/main/timers.ts`.

use std::sync::LazyLock;

use ceflyrics_core::timers::{TimerConfig, TimerKind};
use ceflyrics_core::util::js_slice;
use regex::Regex;
use rusqlite::{Connection, params};

pub use ceflyrics_core::api::TimerInput;

use crate::{Result, StoreError};

pub struct TimerService<'a> {
    db: &'a Connection,
}

impl<'a> TimerService<'a> {
    pub fn new(db: &'a Connection) -> Self {
        Self { db }
    }

    pub fn list(&self) -> Result<Vec<TimerConfig>> {
        let mut statement =
            self.db.prepare("SELECT id, name, kind, seconds, clock, message FROM timers ORDER BY id")?;
        let rows = statement.query_map([], |row| {
            let kind_text: String = row.get(2)?;
            let kind = match kind_text.as_str() {
                "clock" => TimerKind::Clock,
                _ => TimerKind::Duration,
            };
            Ok(TimerConfig {
                id: row.get(0)?,
                name: row.get(1)?,
                kind,
                seconds: row.get(3)?,
                clock: row.get(4)?,
                message: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn save(&self, input: &TimerInput) -> Result<i64> {
        let clean_name = js_slice(input.name.trim(), 60);
        if clean_name.is_empty() {
            return Err(StoreError::Message("Falta el nombre del temporizador".into()));
        }
        if input.kind == TimerKind::Duration && !(input.seconds > 0) {
            return Err(StoreError::Message("Poné una duración mayor a cero".into()));
        }
        if input.kind == TimerKind::Clock {
            static HOUR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([01][0-9]|2[0-3]):[0-5][0-9]$").unwrap());
            if !HOUR.is_match(&input.clock) {
                return Err(StoreError::Message("Elegí una hora".into()));
            }
        }
        let kind = match input.kind {
            TimerKind::Duration => "duration",
            TimerKind::Clock => "clock",
        };
        let message = js_slice(input.message.trim(), 200);
        match input.id.filter(|id| *id != 0) {
            Some(id) => {
                self.db.execute(
                    "UPDATE timers SET name = ?1, kind = ?2, seconds = ?3, clock = ?4, message = ?5 WHERE id = ?6",
                    params![clean_name, kind, input.seconds, input.clock, message, id],
                )?;
                Ok(id)
            }
            None => {
                self.db.execute(
                    "INSERT INTO timers (name, kind, seconds, clock, message) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![clean_name, kind, input.seconds, input.clock, message],
                )?;
                Ok(self.db.last_insert_rowid())
            }
        }
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM timers WHERE id = ?1", params![id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::open_in_memory;

    fn input(id: Option<i64>, name: &str, kind: TimerKind, seconds: i64, clock: &str) -> TimerInput {
        TimerInput { id, name: name.into(), kind, seconds, clock: clock.into(), message: "Comenzamos".into() }
    }

    #[test]
    fn guarda_edita_y_borra_temporizadores() {
        let db = open_in_memory().unwrap();
        let timers = TimerService::new(&db);
        let base = input(None, "Culto", TimerKind::Clock, 0, "19:00");
        let id = timers.save(&base).unwrap();
        timers.save(&input(None, "Ofrenda", TimerKind::Duration, 90, "")).unwrap();
        let names: Vec<String> = timers.list().unwrap().into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["Culto", "Ofrenda"]);

        timers.save(&TimerInput { id: Some(id), clock: "20:30".into(), ..base }).unwrap();
        assert_eq!(timers.list().unwrap()[0].clock, "20:30");
        timers.remove(id).unwrap();
        assert_eq!(timers.list().unwrap().len(), 1);
    }

    #[test]
    fn no_guarda_un_temporizador_incompleto() {
        let db = open_in_memory().unwrap();
        let timers = TimerService::new(&db);
        let error = timers.save(&input(None, " ", TimerKind::Duration, 60, "")).unwrap_err().to_string();
        assert!(error.contains("nombre"));
        let error = timers.save(&input(None, "Culto", TimerKind::Duration, 0, "")).unwrap_err().to_string();
        assert!(error.contains("duración"));
        let error = timers.save(&input(None, "Culto", TimerKind::Clock, 0, "99:99")).unwrap_err().to_string();
        assert!(error.contains("hora"));
    }
}
