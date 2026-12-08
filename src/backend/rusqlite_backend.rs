//! Official SQLite backend powered by `rusqlite` (bundled SQLite with FTS5).

use std::{path::Path, sync::OnceLock, time::Duration};

use rusqlite::{OpenFlags, params_from_iter, types::Value as RusqliteValue, types::ValueRef};

use crate::{
    backend::{Backend, Connection, encode_sqlite_uri_path},
    error::{Result, SqliteError},
    value::{BackendInfo, ExecResult, OpenOptions, SqlRow, SqlValue},
};

/// Official C SQLite driver via `rusqlite` (bundled).
pub struct RusqliteBackend;

impl Backend for RusqliteBackend {
    fn info() -> BackendInfo {
        static INFO: OnceLock<BackendInfo> = OnceLock::new();
        INFO.get_or_init(|| {
            let fts5 = probe_fts5();
            BackendInfo {
                engine: "sqlite".to_owned(),
                version: rusqlite::version().to_owned(),
                fts5,
            }
        })
        .clone()
    }

    fn open(path: &str, options: &OpenOptions) -> Result<Box<dyn Connection>> {
        let immutable = options.immutable.unwrap_or(false);
        let read_only = options.read_only.unwrap_or(false) || immutable;
        let create = options.create.unwrap_or(!read_only);
        let wal = options.wal.unwrap_or(true);
        let busy_timeout_ms = options.busy_timeout_ms.unwrap_or(5_000);

        let conn = if path == ":memory:" {
            rusqlite::Connection::open_in_memory().map_err(map_err)?
        } else {
            if !read_only && create {
                if let Some(parent) = Path::new(path).parent()
                    && !parent.as_os_str().is_empty()
                {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        SqliteError::engine(
                            format!("failed to create parent directory {}: {e}", parent.display()),
                            Some("SQLITE_CANTOPEN".to_owned()),
                        )
                    })?;
                }
            }

            if immutable {
                let uri = format!("file:{}?mode=ro&immutable=1", encode_sqlite_uri_path(path));
                let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
                    | OpenFlags::SQLITE_OPEN_URI
                    | OpenFlags::SQLITE_OPEN_NO_MUTEX;
                rusqlite::Connection::open_with_flags(&uri, flags).map_err(map_err)?
            } else if read_only {
                let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
                rusqlite::Connection::open_with_flags(path, flags).map_err(map_err)?
            } else {
                let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
                if create {
                    flags |= OpenFlags::SQLITE_OPEN_CREATE;
                }
                rusqlite::Connection::open_with_flags(path, flags).map_err(map_err)?
            }
        };

        if !immutable && busy_timeout_ms > 0 {
            conn.busy_timeout(Duration::from_millis(u64::from(busy_timeout_ms)))
                .map_err(map_err)?;
        }

        if !read_only && path != ":memory:" && wal {
            conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
                .map_err(map_err)?;
        }

        Ok(Box::new(RusqliteConnection { conn: Some(conn) }))
    }
}

struct RusqliteConnection {
    conn: Option<rusqlite::Connection>,
}

impl RusqliteConnection {
    fn conn(&self) -> Result<&rusqlite::Connection> {
        self.conn.as_ref().ok_or(SqliteError::Closed)
    }
}

impl Connection for RusqliteConnection {
    fn exec(&mut self, sql: &str) -> Result<()> {
        self.conn()?.execute_batch(sql).map_err(map_err)
    }

    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<ExecResult> {
        let conn = self.conn()?;
        let bound: Vec<RusqliteValue> = params.iter().map(to_rusqlite_value).collect();
        let changes = conn
            .execute(sql, params_from_iter(bound.iter()))
            .map_err(map_err)? as u64;
        let last_insert_row_id = conn.last_insert_rowid();
        Ok(ExecResult {
            changes,
            last_insert_row_id,
        })
    }

    fn query(&mut self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(sql).map_err(map_err)?;
        let col_names: Vec<String> = stmt.column_names().into_iter().map(str::to_owned).collect();
        let bound: Vec<RusqliteValue> = params.iter().map(to_rusqlite_value).collect();
        let mut rows_iter = stmt
            .query(params_from_iter(bound.iter()))
            .map_err(map_err)?;
        let mut out = Vec::new();
        while let Some(row) = rows_iter.next().map_err(map_err)? {
            let mut cols = Vec::with_capacity(col_names.len());
            for (idx, name) in col_names.iter().enumerate() {
                let raw = row.get_ref(idx).map_err(map_err)?;
                cols.push((name.clone(), from_rusqlite_ref(raw)));
            }
            out.push(SqlRow::new(cols));
        }
        Ok(out)
    }

    fn close(&mut self) -> Result<()> {
        if let Some(conn) = self.conn.take() {
            conn.close().map_err(|(_, err)| map_err(err))?;
        }
        Ok(())
    }
}

fn to_rusqlite_value(v: &SqlValue) -> RusqliteValue {
    match v {
        SqlValue::Null => RusqliteValue::Null,
        SqlValue::Integer(i) => RusqliteValue::Integer(*i),
        SqlValue::Real(f) => RusqliteValue::Real(*f),
        SqlValue::Text(s) => RusqliteValue::Text(s.clone()),
        SqlValue::Bool(b) => RusqliteValue::Integer(i64::from(*b)),
        SqlValue::Blob(b) => RusqliteValue::Blob(b.clone()),
    }
}

fn from_rusqlite_ref(v: ValueRef<'_>) -> SqlValue {
    match v {
        ValueRef::Null => SqlValue::Null,
        ValueRef::Integer(i) => SqlValue::Integer(i),
        ValueRef::Real(f) => SqlValue::Real(f),
        ValueRef::Text(bytes) => SqlValue::Text(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(bytes) => SqlValue::Blob(bytes.to_vec()),
    }
}

fn map_err(err: rusqlite::Error) -> SqliteError {
    let code = match &err {
        rusqlite::Error::SqliteFailure(ffi_err, _) => Some(format!("{:?}", ffi_err.code)),
        _ => None,
    };
    SqliteError::engine(err.to_string(), code)
}

fn probe_fts5() -> bool {
    let Ok(conn) = rusqlite::Connection::open_in_memory() else {
        return false;
    };
    conn.execute_batch("CREATE VIRTUAL TABLE _nsh_fts5_probe USING fts5(content);")
        .is_ok()
}
