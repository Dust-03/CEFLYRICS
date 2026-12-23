//! Apertura y migración de la base SQLite. Port de `src/main/db/database.ts`.

use std::path::Path;

use rusqlite::Connection;

use crate::migrations::{MIGRATIONS, Migration};
use crate::{Result, StoreError};

pub fn open_database(file: &Path) -> Result<Connection> {
    let mut conn = Connection::open(file)?;
    configure(&conn)?;
    migrate(&mut conn, MIGRATIONS)?;
    Ok(conn)
}

pub fn open_in_memory() -> Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    configure(&conn)?;
    migrate(&mut conn, MIGRATIONS)?;
    Ok(conn)
}

fn configure(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA temp_store = MEMORY;
         PRAGMA mmap_size = 67108864;",
    )?;
    Ok(())
}

pub fn schema_version(conn: &Connection) -> Result<i32> {
    Ok(conn.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

// Cada migración corre en su transacción: si falla, la base queda como estaba.
pub fn migrate(conn: &mut Connection, migrations: &[Migration]) -> Result<()> {
    let current = schema_version(conn)?;
    let latest = migrations.last().map(|migration| migration.version).unwrap_or(0);
    if current > latest {
        return Err(StoreError::Message(format!(
            "La base está en la versión {current} y este programa llega a la {latest}: hay que actualizarlo."
        )));
    }
    for migration in migrations {
        if migration.version <= current {
            continue;
        }
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)?;
        tx.pragma_update(None, "user_version", migration.version)?;
        tx.commit()?;
    }
    Ok(())
}
