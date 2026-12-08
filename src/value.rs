//! Shared SQL data types, options, and NSH `JsValue` conversions.

use std::collections::BTreeMap;

/// Active backend metadata returned by `backendInfo()`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BackendInfo {
    /// Active engine name: `"sqlite"` or `"turso"`.
    pub engine: String,
    /// Engine version reported by `sqlite_version()`.
    pub version: String,
    /// Whether SQLite FTS5 virtual tables are available.
    pub fts5: bool,
}

/// Options accepted by `Database.open(path, options?)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
#[cfg_attr(feature = "nsh", prop(exact))]
pub struct OpenOptions {
    /// Open in read-only mode (no writes permitted; requires only `fs.read` under NSH).
    pub read_only: Option<bool>,
    /// Open with SQLite `immutable=1` URI flag (safe for reading external/snapshot DBs with zero writes/locks).
    pub immutable: Option<bool>,
    /// Create the database file and missing parent directories if absent (default `true` for writable opens).
    pub create: Option<bool>,
    /// Enable WAL journal mode (`PRAGMA journal_mode = WAL`) on writable file databases (default `true`).
    pub wal: Option<bool>,
    /// Busy timeout in milliseconds (default `5000`).
    pub busy_timeout_ms: Option<u32>,
}

/// Result returned by `db.execute(sql, params?)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct ExecResult {
    /// Number of rows inserted, updated, or deleted by the statement.
    pub changes: u64,
    /// Rowid of the most recent successful `INSERT` into a rowid table.
    pub last_insert_row_id: i64,
}

/// One statement in an atomic `db.batch(statements)` transaction.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
#[cfg_attr(feature = "nsh", prop(exact))]
pub struct SqlStatement {
    /// Parameterized SQL statement.
    pub sql: String,
    /// Optional positional parameters (`?` / `?1`).
    pub params: Option<Vec<SqlValue>>,
}

/// A SQL parameter or column value crossing between Rust and JavaScript.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlValue {
    /// SQL `NULL`.
    Null,
    /// 64-bit signed integer.
    Integer(i64),
    /// 64-bit IEEE-754 floating-point number.
    Real(f64),
    /// UTF-8 text.
    Text(String),
    /// Boolean (bound as SQLite `0` / `1`).
    Bool(bool),
    /// Binary BLOB (`Uint8Array` in JS).
    Blob(Vec<u8>),
}

impl SqlValue {
    /// Returns the inner string if this value is `Text`.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s),
            _ => None,
        }
    }

    /// Returns the inner integer if this value is `Integer` (or `Bool` as 0/1).
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Integer(v) => Some(*v),
            Self::Bool(b) => Some(i64::from(*b)),
            _ => None,
        }
    }

    /// Returns the inner float if this value is `Real` or `Integer`.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Real(v) => Some(*v),
            Self::Integer(v) => Some(*v as f64),
            _ => None,
        }
    }

    /// Returns the inner bytes if this value is `Blob`.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Blob(b) => Some(b),
            _ => None,
        }
    }

    /// Returns true if this value is `Null`.
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
}

impl From<i64> for SqlValue {
    fn from(v: i64) -> Self {
        Self::Integer(v)
    }
}

impl From<i32> for SqlValue {
    fn from(v: i32) -> Self {
        Self::Integer(i64::from(v))
    }
}

impl From<f64> for SqlValue {
    fn from(v: f64) -> Self {
        Self::Real(v)
    }
}

impl From<bool> for SqlValue {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<String> for SqlValue {
    fn from(v: String) -> Self {
        Self::Text(v)
    }
}

impl From<&str> for SqlValue {
    fn from(v: &str) -> Self {
        Self::Text(v.to_owned())
    }
}

impl From<Vec<u8>> for SqlValue {
    fn from(v: Vec<u8>) -> Self {
        Self::Blob(v)
    }
}

impl From<&[u8]> for SqlValue {
    fn from(v: &[u8]) -> Self {
        Self::Blob(v.to_vec())
    }
}

impl<T: Into<SqlValue>> From<Option<T>> for SqlValue {
    fn from(v: Option<T>) -> Self {
        match v {
            Some(inner) => inner.into(),
            None => Self::Null,
        }
    }
}

/// A single query result row preserving column order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SqlRow {
    columns: Vec<(String, SqlValue)>,
}

impl SqlRow {
    /// Creates a row from column `(name, value)` pairs.
    pub fn new(columns: Vec<(String, SqlValue)>) -> Self {
        Self { columns }
    }

    /// Returns the value of column `name`, if present.
    pub fn get(&self, name: &str) -> Option<&SqlValue> {
        self.columns
            .iter()
            .find_map(|(k, v)| (k == name).then_some(v))
    }

    /// Returns the underlying `(name, value)` slice.
    pub fn columns(&self) -> &[(String, SqlValue)] {
        &self.columns
    }

    /// Consumes the row into its `(name, value)` pairs.
    pub fn into_columns(self) -> Vec<(String, SqlValue)> {
        self.columns
    }

    /// Converts the row into an ordered `BTreeMap`.
    pub fn into_map(self) -> BTreeMap<String, SqlValue> {
        self.columns.into_iter().collect()
    }

    /// Number of columns in the row.
    pub fn len(&self) -> usize {
        self.columns.len()
    }

    /// Returns true if the row has no columns.
    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }
}

/// A PRAGMA assignment value (`string | number`).
#[derive(Debug, Clone, PartialEq)]
pub enum PragmaValue {
    /// Text or keyword value (e.g. `"WAL"`, `"NORMAL"`, `"ON"`).
    String(String),
    /// Numeric value (e.g. `1`, `5000`).
    Number(f64),
}

impl From<&str> for PragmaValue {
    fn from(s: &str) -> Self {
        Self::String(s.to_owned())
    }
}

impl From<String> for PragmaValue {
    fn from(s: String) -> Self {
        Self::String(s)
    }
}

impl From<i32> for PragmaValue {
    fn from(n: i32) -> Self {
        Self::Number(f64::from(n))
    }
}

impl From<i64> for PragmaValue {
    fn from(n: i64) -> Self {
        Self::Number(n as f64)
    }
}

impl From<u32> for PragmaValue {
    fn from(n: u32) -> Self {
        Self::Number(f64::from(n))
    }
}

impl From<f64> for PragmaValue {
    fn from(n: f64) -> Self {
        Self::Number(n)
    }
}

/// Result returned by `db.pragma(name, value?)`.
#[derive(Debug, Clone, PartialEq)]
pub enum PragmaResult {
    /// No rows returned (for example `PRAGMA user_version = 1`).
    Null,
    /// Single row with a single column (for example `PRAGMA journal_mode` -> `"wal"`).
    Scalar(SqlValue),
    /// Single row with multiple columns.
    Row(SqlRow),
    /// Multiple rows (for example `PRAGMA table_info(...)`).
    Rows(Vec<SqlRow>),
}

impl PragmaResult {
    /// Collapses query rows into an ergonomic PRAGMA result.
    pub fn from_rows(mut rows: Vec<SqlRow>) -> Self {
        match rows.len() {
            0 => Self::Null,
            1 => {
                let row = rows.pop().expect("len checked");
                if row.len() == 1 {
                    Self::Scalar(row.into_columns().pop().expect("len checked").1)
                } else {
                    Self::Row(row)
                }
            }
            _ => Self::Rows(rows),
        }
    }
}

#[cfg(feature = "nsh")]
mod nsh_conversions {
    use nsh_core::element::{JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, TsTypes};

    use super::{PragmaResult, PragmaValue, SqlRow, SqlValue};

    /// Maximum safe integer in JavaScript (`2^53 - 1`).
    const MAX_SAFE_INT: f64 = 9_007_199_254_740_991.0;

    impl JsValue for SqlValue {
        fn ts_type(types: &mut TsTypes) -> String {
            types.declare("SqlValue", |_| {
                "/** A SQL parameter or column value. */\n\
                 export type SqlValue = null | number | string | boolean | Uint8Array;"
                    .into()
            })
        }

        fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
            match value.kind() {
                JsKind::Null | JsKind::Undefined => Ok(SqlValue::Null),
                JsKind::Bool => Ok(SqlValue::Bool(
                    value
                        .as_bool()
                        .ok_or_else(|| value.expected("a boolean"))?,
                )),
                JsKind::Number => {
                    let n = value
                        .as_number()
                        .ok_or_else(|| value.expected("a number"))?;
                    if n.is_finite() && n.fract() == 0.0 && n.abs() <= MAX_SAFE_INT {
                        Ok(SqlValue::Integer(n as i64))
                    } else {
                        Ok(SqlValue::Real(n))
                    }
                }
                JsKind::String => Ok(SqlValue::Text(
                    value
                        .as_string()
                        .ok_or_else(|| value.expected("a string"))?,
                )),
                JsKind::Object => {
                    if let Some(bytes) = value.as_bytes() {
                        Ok(SqlValue::Blob(bytes))
                    } else {
                        Err(value.expected("null, a number, a string, a boolean, or a Uint8Array"))
                    }
                }
                _ => Err(value.expected("null, a number, a string, a boolean, or a Uint8Array")),
            }
        }

        fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
            match self {
                SqlValue::Null => Ok(JsOwned::new(host, host.null())),
                SqlValue::Integer(v) => Ok(JsOwned::new(host, host.new_number(*v as f64))),
                SqlValue::Real(v) => Ok(JsOwned::new(host, host.new_number(*v))),
                SqlValue::Text(s) => Ok(JsOwned::new(host, host.new_string(s)?)),
                SqlValue::Bool(b) => Ok(JsOwned::new(host, host.new_bool(*b))),
                SqlValue::Blob(bytes) => Ok(JsOwned::new(host, host.new_bytes(bytes)?)),
            }
        }
    }

    impl JsValue for SqlRow {
        fn ts_type(types: &mut TsTypes) -> String {
            let val = SqlValue::ts_type(types);
            format!("Record<string, {val}>")
        }

        fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
            if value.kind() != JsKind::Object {
                return Err(value.expected("a row object"));
            }
            let keys = value.keys()?;
            let mut columns = Vec::with_capacity(keys.len());
            for key in keys {
                let field = value.field(&key)?;
                let val = SqlValue::from_js(field.get())?;
                columns.push((key, val));
            }
            Ok(SqlRow::new(columns))
        }

        fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
            let object = JsOwned::new(host, host.new_object()?);
            for (key, value) in self.columns() {
                let js_val = value.to_js(host)?;
                host.set_field(object.get().raw(), key, js_val.into_raw())?;
            }
            Ok(object)
        }
    }

    impl JsValue for PragmaValue {
        fn ts_type(_types: &mut TsTypes) -> String {
            "string | number".into()
        }

        fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
            match value.kind() {
                JsKind::String => Ok(PragmaValue::String(
                    value
                        .as_string()
                        .ok_or_else(|| value.expected("a string"))?,
                )),
                JsKind::Number => {
                    let n = value
                        .as_number()
                        .ok_or_else(|| value.expected("a number"))?;
                    if !n.is_finite() {
                        return Err(value.expected("a finite number"));
                    }
                    Ok(PragmaValue::Number(n))
                }
                _ => Err(value.expected("a string or number")),
            }
        }

        fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
            match self {
                PragmaValue::String(s) => Ok(JsOwned::new(host, host.new_string(s)?)),
                PragmaValue::Number(n) => Ok(JsOwned::new(host, host.new_number(*n))),
            }
        }
    }

    impl JsValue for PragmaResult {
        fn ts_type(_types: &mut TsTypes) -> String {
            "unknown".into()
        }

        fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
            match value.kind() {
                JsKind::Null | JsKind::Undefined => Ok(PragmaResult::Null),
                _ => Ok(PragmaResult::Scalar(SqlValue::from_js(value)?)),
            }
        }

        fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
            match self {
                PragmaResult::Null => Ok(JsOwned::new(host, host.null())),
                PragmaResult::Scalar(v) => v.to_js(host),
                PragmaResult::Row(row) => row.to_js(host),
                PragmaResult::Rows(rows) => rows.to_js(host),
            }
        }
    }
}
