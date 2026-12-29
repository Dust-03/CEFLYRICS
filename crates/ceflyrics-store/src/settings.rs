//! Ajustes sueltos en la tabla `settings` como JSON. Port de `src/main/settings.ts`.

use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::Result;

pub fn read_setting<T: DeserializeOwned>(conn: &Connection, key: &str) -> Result<Option<T>> {
    let raw: Option<String> =
        conn.query_row("SELECT value_json FROM settings WHERE key = ?1", params![key], |row| row.get(0)).optional()?;
    match raw {
        Some(raw) => Ok(Some(serde_json::from_str(&raw)?)),
        None => Ok(None),
    }
}

/// Los botones de salida de la consola.
pub const KEY_BUTTONS_KEY: &str = "key-buttons";

pub fn read_setting_value(conn: &Connection, key: &str) -> Result<Option<Value>> {
    read_setting(conn, key)
}

pub fn write_setting(conn: &Connection, key: &str, value: &Value) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value_json) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json",
        params![key, serde_json::to_string(value)?],
    )?;
    Ok(())
}

pub fn write_setting_owned<T: serde::Serialize>(conn: &Connection, key: &str, value: &T) -> Result<()> {
    write_setting(conn, key, &serde_json::to_value(value)?)
}
