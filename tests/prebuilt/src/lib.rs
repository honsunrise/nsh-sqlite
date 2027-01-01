use nsh_core::prelude::*;
use nsh_sqlite::{Database, SqlValue};

#[module]
pub struct Probe;

#[module(flat)]
impl Probe {
    pub fn round_trip(values: Vec<String>) -> Result<Vec<String>, String> {
        read_back(values).map_err(|error| error.to_string())
    }
}

fn read_back(values: Vec<String>) -> nsh_sqlite::Result<Vec<String>> {
    let mut db = Database::open_in_memory()?;
    db.exec("CREATE TABLE entries(value TEXT UNIQUE NOT NULL)")?;
    for value in values {
        db.execute("INSERT INTO entries VALUES (?)", &[SqlValue::Text(value)])?;
    }
    let rows = db.query("SELECT value FROM entries ORDER BY rowid", &[])?;
    db.close()?;
    rows.into_iter()
        .map(|row| {
            row.get("value")
                .and_then(SqlValue::as_str)
                .map(str::to_owned)
                .ok_or_else(|| nsh_sqlite::SqliteError::invalid_argument("expected a text column"))
        })
        .collect()
}

#[native_module("sqlite-probe")]
fn native(registry: &mut Registry) {
    registry.module::<Probe>();
}
