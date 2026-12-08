//! Pluggable SQLite backend abstraction (`sqlite` via `rusqlite` or `turso` pure-Rust).

use crate::{
    error::{Result, SqliteError},
    value::{BackendInfo, ExecResult, OpenOptions, PragmaResult, PragmaValue, SqlRow, SqlValue},
};

#[cfg(feature = "sqlite")]
pub mod rusqlite_backend;

#[cfg(feature = "turso")]
pub mod turso_backend;

#[cfg(not(any(feature = "sqlite", feature = "turso")))]
compile_error!("`nsh-sqlite` requires at least one backend feature: enable `sqlite` or `turso`.");

/// Backend-agnostic database connection contract implemented by both `rusqlite` and `turso`.
pub trait Connection: Send {
    /// Executes one or more SQL statements without returning rows.
    fn exec(&mut self, sql: &str) -> Result<()>;

    /// Executes a single parameterized DML/DDL statement and returns row change metadata.
    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<ExecResult>;

    /// Executes a parameterized SQL query and returns all rows.
    fn query(&mut self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>>;

    /// Executes a parameterized SQL query and returns the first row, if any.
    fn query_one(&mut self, sql: &str, params: &[SqlValue]) -> Result<Option<SqlRow>> {
        let mut rows = self.query(sql, params)?;
        Ok(rows.drain(..).next())
    }

    /// Begins a transaction (`BEGIN`).
    fn begin(&mut self) -> Result<()> {
        self.exec("BEGIN")
    }

    /// Commits the current transaction (`COMMIT`).
    fn commit(&mut self) -> Result<()> {
        self.exec("COMMIT")
    }

    /// Rolls back the current transaction (`ROLLBACK`).
    fn rollback(&mut self) -> Result<()> {
        self.exec("ROLLBACK")
    }

    /// Reads or sets a SQLite PRAGMA safely.
    fn pragma(&mut self, name: &str, value: Option<&PragmaValue>) -> Result<PragmaResult> {
        let sql = format_pragma_sql(name, value)?;
        let rows = self.query(&sql, &[])?;
        Ok(PragmaResult::from_rows(rows))
    }

    /// Closes the connection cleanly.
    fn close(&mut self) -> Result<()>;
}

/// Backend driver factory contract.
pub trait Backend {
    /// Returns metadata for this backend (`engine`, `version`, `fts5`).
    fn info() -> BackendInfo;

    /// Opens a database at `path` (or `":memory:"`) with `options`.
    fn open(path: &str, options: &OpenOptions) -> Result<Box<dyn Connection>>;
}

/// Returns metadata for the active default backend selected by Cargo features.
///
/// When `sqlite` is enabled (the default), official bundled SQLite (`rusqlite`) is active.
/// When built with `--no-default-features --features turso` (or `nsh,turso`), Turso is active.
pub fn active_backend_info() -> BackendInfo {
    #[cfg(feature = "sqlite")]
    {
        rusqlite_backend::RusqliteBackend::info()
    }
    #[cfg(all(not(feature = "sqlite"), feature = "turso"))]
    {
        turso_backend::TursoBackend::info()
    }
}

/// Opens a connection using the active default backend selected by Cargo features.
pub fn open_active(path: &str, options: &OpenOptions) -> Result<Box<dyn Connection>> {
    #[cfg(feature = "sqlite")]
    {
        rusqlite_backend::RusqliteBackend::open(path, options)
    }
    #[cfg(all(not(feature = "sqlite"), feature = "turso"))]
    {
        turso_backend::TursoBackend::open(path, options)
    }
}

/// Validates and formats a PRAGMA statement to prevent SQL injection via PRAGMA names or values.
pub fn format_pragma_sql(name: &str, value: Option<&PragmaValue>) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(SqliteError::invalid_argument("PRAGMA name cannot be empty"));
    }
    // Allow `pragma_name` or `schema.pragma_name`, plus optional safe parenthesized arg like `table_info(foo)`.
    if let Some((fn_name, rest)) = trimmed.split_once('(') {
        if value.is_some() {
            return Err(SqliteError::invalid_argument(
                "cannot assign a value to a parameterized PRAGMA call",
            ));
        }
        let arg = rest.strip_suffix(')').ok_or_else(|| {
            SqliteError::invalid_argument(format!("malformed PRAGMA call `{name}`"))
        })?;
        validate_ident(fn_name.trim())?;
        let arg_trimmed = arg.trim().trim_matches('"').trim_matches('\'');
        if arg_trimmed.is_empty()
            || !arg_trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            return Err(SqliteError::invalid_argument(format!(
                "invalid PRAGMA argument `{arg}`"
            )));
        }
        return Ok(format!("PRAGMA {}('{}')", fn_name.trim(), arg_trimmed));
    }

    validate_ident(trimmed)?;
    match value {
        None => Ok(format!("PRAGMA {trimmed}")),
        Some(PragmaValue::Number(n)) => {
            if !n.is_finite() {
                return Err(SqliteError::invalid_argument(
                    "PRAGMA numeric value must be finite",
                ));
            }
            if n.fract() == 0.0 {
                Ok(format!("PRAGMA {trimmed} = {}", *n as i64))
            } else {
                Ok(format!("PRAGMA {trimmed} = {n}"))
            }
        }
        Some(PragmaValue::String(s)) => {
            let v = s.trim();
            if v.is_empty() || v.contains([';', '\0', '\n', '\r']) {
                return Err(SqliteError::invalid_argument(format!(
                    "invalid PRAGMA value `{s}`"
                )));
            }
            if v.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            {
                Ok(format!("PRAGMA {trimmed} = {v}"))
            } else {
                let escaped = v.replace('\'', "''");
                Ok(format!("PRAGMA {trimmed} = '{escaped}'"))
            }
        }
    }
}

fn validate_ident(ident: &str) -> Result<()> {
    if ident.is_empty() {
        return Err(SqliteError::invalid_argument("PRAGMA name cannot be empty"));
    }
    let valid = ident.split('.').all(|part| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !part.chars().next().unwrap().is_ascii_digit()
    });
    if !valid {
        return Err(SqliteError::invalid_argument(format!(
            "invalid PRAGMA identifier `{ident}`"
        )));
    }
    Ok(())
}

/// Percent-encodes a filesystem path for a SQLite `file:` URI.
pub fn encode_sqlite_uri_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 16);
    for b in path.bytes() {
        match b {
            b'?' => out.push_str("%3F"),
            b'#' => out.push_str("%23"),
            b'%' => out.push_str("%25"),
            b' ' => out.push_str("%20"),
            _ => out.push(b as char),
        }
    }
    out
}
