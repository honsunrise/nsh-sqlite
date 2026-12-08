//! Pure-Rust SQLite-compatible backend powered by `turso` (Limbo / Turso Database).

use std::{
    future::Future,
    path::Path,
    pin::pin,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
    time::Duration,
};

use crate::{
    backend::{Backend, Connection},
    error::{Result, SqliteError},
    value::{BackendInfo, ExecResult, OpenOptions, SqlRow, SqlValue},
};

/// Turso pure-Rust SQLite-compatible engine driver.
pub struct TursoBackend;

impl Backend for TursoBackend {
    fn info() -> BackendInfo {
        static INFO: OnceLock<BackendInfo> = OnceLock::new();
        INFO.get_or_init(|| {
            let (version, fts5) = probe_turso_info();
            BackendInfo {
                engine: "turso".to_owned(),
                version,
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

        if path != ":memory:" {
            let file_path = Path::new(path);
            if read_only || !create {
                if !file_path.exists() {
                    return Err(SqliteError::engine(
                        format!("unable to open database file: {path}"),
                        Some("SQLITE_CANTOPEN".to_owned()),
                    ));
                }
            } else if let Some(parent) = file_path.parent()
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

        let db = block_on(turso::Builder::new_local(path).read_only(read_only).build())
            .map_err(map_err)?;
        let conn = db.connect().map_err(map_err)?;

        if !read_only && busy_timeout_ms > 0 {
            conn.busy_timeout(Duration::from_millis(u64::from(busy_timeout_ms)))
                .map_err(map_err)?;
        }

        if !read_only && path != ":memory:" && wal {
            let _ = block_on(conn.execute_batch("PRAGMA journal_mode = WAL;"));
        }

        Ok(Box::new(TursoConnection {
            state: Some(TursoState { _db: db, conn }),
        }))
    }
}

struct TursoState {
    _db: turso::Database,
    conn: turso::Connection,
}

struct TursoConnection {
    state: Option<TursoState>,
}

impl TursoConnection {
    fn conn(&self) -> Result<&turso::Connection> {
        self.state
            .as_ref()
            .map(|s| &s.conn)
            .ok_or(SqliteError::Closed)
    }
}

impl Connection for TursoConnection {
    fn exec(&mut self, sql: &str) -> Result<()> {
        let conn = self.conn()?;
        block_on(conn.execute_batch(sql)).map_err(map_err)
    }

    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<ExecResult> {
        let conn = self.conn()?;
        let turso_params: Vec<turso::Value> = params.iter().map(to_turso_value).collect();
        let changes = block_on(conn.execute(sql, turso_params)).map_err(map_err)?;
        let last_insert_row_id = conn.last_insert_rowid();
        Ok(ExecResult {
            changes,
            last_insert_row_id,
        })
    }

    fn query(&mut self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>> {
        let conn = self.conn()?;
        let turso_params: Vec<turso::Value> = params.iter().map(to_turso_value).collect();
        let mut rows = block_on(conn.query(sql, turso_params)).map_err(map_err)?;
        let col_names = rows.column_names();
        let mut out = Vec::new();
        while let Some(row) = block_on(rows.next()).map_err(map_err)? {
            let mut cols = Vec::with_capacity(col_names.len());
            for (idx, name) in col_names.iter().enumerate() {
                let raw = row.get_value(idx).map_err(map_err)?;
                cols.push((name.clone(), from_turso_value(raw)));
            }
            out.push(SqlRow::new(cols));
        }
        Ok(out)
    }

    fn close(&mut self) -> Result<()> {
        self.state.take();
        Ok(())
    }
}

fn to_turso_value(v: &SqlValue) -> turso::Value {
    match v {
        SqlValue::Null => turso::Value::Null,
        SqlValue::Integer(i) => turso::Value::Integer(*i),
        SqlValue::Real(f) => turso::Value::Real(*f),
        SqlValue::Text(s) => turso::Value::Text(s.clone()),
        SqlValue::Bool(b) => turso::Value::Integer(i64::from(*b)),
        SqlValue::Blob(b) => turso::Value::Blob(b.clone()),
    }
}

fn from_turso_value(v: turso::Value) -> SqlValue {
    match v {
        turso::Value::Null => SqlValue::Null,
        turso::Value::Integer(i) => SqlValue::Integer(i),
        turso::Value::Real(f) => SqlValue::Real(f),
        turso::Value::Text(s) => SqlValue::Text(s),
        turso::Value::Blob(b) => SqlValue::Blob(b),
    }
}

fn map_err(err: turso::Error) -> SqliteError {
    let code = match &err {
        turso::Error::Busy(_) | turso::Error::BusySnapshot(_) => Some("SQLITE_BUSY".to_owned()),
        turso::Error::Constraint(_) => Some("SQLITE_CONSTRAINT".to_owned()),
        turso::Error::Readonly(_) => Some("SQLITE_READONLY".to_owned()),
        turso::Error::DatabaseFull(_) => Some("SQLITE_FULL".to_owned()),
        turso::Error::NotAdb(_) => Some("SQLITE_NOTADB".to_owned()),
        turso::Error::Corrupt(_) => Some("SQLITE_CORRUPT".to_owned()),
        turso::Error::Misuse(_) => Some("SQLITE_MISUSE".to_owned()),
        turso::Error::Interrupt(_) => Some("SQLITE_INTERRUPT".to_owned()),
        turso::Error::IoError(_, _) => Some("SQLITE_IOERR".to_owned()),
        _ => None,
    };
    SqliteError::engine(err.to_string(), code)
}

fn probe_turso_info() -> (String, bool) {
    let Ok(db) = block_on(turso::Builder::new_local(":memory:").build()) else {
        return ("turso-0.8.4".to_owned(), false);
    };
    let Ok(conn) = db.connect() else {
        return ("turso-0.8.4".to_owned(), false);
    };
    let version = block_on(async {
        let mut rows = conn.query("SELECT sqlite_version()", ()).await?;
        if let Some(row) = rows.next().await?
            && let Ok(turso::Value::Text(v)) = row.get_value(0)
        {
            return Ok::<_, turso::Error>(v);
        }
        Ok("turso-0.8.4".to_owned())
    })
    .unwrap_or_else(|_| "turso-0.8.4".to_owned());

    let fts5 = block_on(
        conn.execute_batch("CREATE VIRTUAL TABLE _nsh_fts5_probe USING fts5(content);"),
    )
    .is_ok();

    (version, fts5)
}

/// Minimal zero-dependency executor for driving local Turso I/O futures synchronously.
///
/// Turso local futures advance I/O during `poll()` (via `turso_core::IO::step()`) and may return
/// `Poll::Pending` without registering an external reactor callback; therefore we cooperatively
/// yield and re-poll until ready rather than parking indefinitely.
fn block_on<F: Future>(future: F) -> F::Output {
    struct FlagWaker(AtomicBool);
    impl Wake for FlagWaker {
        fn wake(self: Arc<Self>) {
            self.0.store(true, Ordering::Release);
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.store(true, Ordering::Release);
        }
    }

    let flag = Arc::new(FlagWaker(AtomicBool::new(false)));
    let waker = Waker::from(flag.clone());
    let mut cx = Context::from_waker(&waker);
    let mut fut = pin!(future);

    loop {
        flag.0.store(false, Ordering::Release);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(out) => return out,
            Poll::Pending => {
                if !flag.0.load(Ordering::Acquire) {
                    std::thread::yield_now();
                }
            }
        }
    }
}
