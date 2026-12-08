//! Reusable Native Shell module (`nshm`) for embedded SQLite with selectable backends.
//!
//! # Backends
//!
//! - `sqlite` (enabled by default): official bundled SQLite via [`rusqlite`] with FTS5, WAL mode,
//!   and read-only / immutable URI opens.
//! - `turso`: Turso's pure-Rust SQLite-compatible engine (`--no-default-features --features turso`
//!   or `--no-default-features --features nsh,turso`).
//!
//! Both backends sit behind the same internal [`backend::Connection`] trait so the Rust and
//! TSX APIs remain 100% identical regardless of which backend feature is selected.

#![deny(missing_docs)]

pub mod backend;
pub mod error;
#[cfg(feature = "nsh")]
pub mod nsh_api;
pub mod value;

pub use crate::{
    error::{Result, SqliteError},
    value::{
        BackendInfo, ExecResult, OpenOptions, PragmaResult, PragmaValue, SqlRow, SqlStatement,
        SqlValue,
    },
};

/// Returns metadata describing the active SQLite backend (`engine`, `version`, `fts5`).
pub fn backend_info() -> BackendInfo {
    backend::active_backend_info()
}

/// High-level SQLite database handle backed by the selected [`backend::Connection`] driver.
pub struct Database {
    path: String,
    conn: Option<Box<dyn backend::Connection>>,
}

impl Database {
    /// Opens a database at `path` (or `":memory:"`) using the active Cargo-selected backend.
    pub fn open(path: impl Into<String>, options: OpenOptions) -> Result<Self> {
        let path = path.into();
        let conn = backend::open_active(&path, &options)?;
        Ok(Self {
            path,
            conn: Some(conn),
        })
    }

    /// Opens an in-memory database using the active backend.
    pub fn open_in_memory() -> Result<Self> {
        Self::open(":memory:", OpenOptions::default())
    }

    /// Opens a database with an explicit [`backend::Backend`] implementation.
    pub fn open_with_backend<B: backend::Backend>(
        path: impl Into<String>,
        options: OpenOptions,
    ) -> Result<Self> {
        let path = path.into();
        let conn = B::open(&path, &options)?;
        Ok(Self {
            path,
            conn: Some(conn),
        })
    }

    /// Returns whether this connection is still open.
    pub fn is_open(&self) -> bool {
        self.conn.is_some()
    }

    /// Returns the path (or `":memory:"`) used to open this database.
    pub fn path(&self) -> &str {
        &self.path
    }

    fn conn_mut(&mut self) -> Result<&mut dyn backend::Connection> {
        match self.conn.as_deref_mut() {
            Some(conn) => Ok(conn),
            None => Err(SqliteError::Closed),
        }
    }

    /// Executes one or more SQL statements without returning rows.
    pub fn exec(&mut self, sql: &str) -> Result<()> {
        self.conn_mut()?.exec(sql)
    }

    /// Executes a single parameterized SQL statement and returns change metadata.
    pub fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<ExecResult> {
        self.conn_mut()?.execute(sql, params)
    }

    /// Executes a parameterized SQL query and returns all rows.
    pub fn query(&mut self, sql: &str, params: &[SqlValue]) -> Result<Vec<SqlRow>> {
        self.conn_mut()?.query(sql, params)
    }

    /// Executes a parameterized SQL query and returns the first row, if any.
    pub fn query_one(&mut self, sql: &str, params: &[SqlValue]) -> Result<Option<SqlRow>> {
        self.conn_mut()?.query_one(sql, params)
    }

    /// Begins a transaction (`BEGIN`).
    pub fn begin(&mut self) -> Result<()> {
        self.conn_mut()?.begin()
    }

    /// Commits the current transaction (`COMMIT`).
    pub fn commit(&mut self) -> Result<()> {
        self.conn_mut()?.commit()
    }

    /// Rolls back the current transaction (`ROLLBACK`).
    pub fn rollback(&mut self) -> Result<()> {
        self.conn_mut()?.rollback()
    }

    /// Executes a batch of parameterized statements atomically inside a transaction.
    ///
    /// Automatically rolls back if any statement fails.
    pub fn batch(&mut self, statements: &[SqlStatement]) -> Result<Vec<ExecResult>> {
        self.begin()?;
        let mut results = Vec::with_capacity(statements.len());
        for stmt in statements {
            let params = stmt.params.as_deref().unwrap_or(&[]);
            match self.execute(&stmt.sql, params) {
                Ok(res) => results.push(res),
                Err(err) => {
                    let _ = self.rollback();
                    return Err(err);
                }
            }
        }
        self.commit()?;
        Ok(results)
    }

    /// Reads or updates a SQLite PRAGMA safely.
    pub fn pragma(&mut self, name: &str, value: Option<&PragmaValue>) -> Result<PragmaResult> {
        self.conn_mut()?.pragma(name, value)
    }

    /// Closes the database connection cleanly (idempotent).
    pub fn close(&mut self) -> Result<()> {
        if let Some(mut conn) = self.conn.take() {
            conn.close()?;
        }
        Ok(())
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Native Shell (`nshm`) entry point exporting `backendInfo()` and `Database` under `"nsh-sqlite"`.
#[cfg(feature = "nsh")]
#[nsh_core::prelude::native_module("nsh-sqlite")]
fn native(registry: &mut nsh_core::prelude::Registry) {
    registry
        .module::<nsh_api::SqliteModule>()
        .class::<nsh_api::Database>();
}
