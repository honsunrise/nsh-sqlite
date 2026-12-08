//! Error types for `nsh-sqlite`.

use std::fmt;

/// Errors returned by SQLite / Turso operations.
#[derive(Debug, Clone)]
pub enum SqliteError {
    /// The database handle has already been closed.
    Closed,
    /// Invalid database path, URI, or PRAGMA identifier.
    InvalidArgument(String),
    /// Filesystem capability denied (when running under NSH capability checks).
    AccessDenied {
        /// Human-readable reason.
        message: String,
        /// The requested path.
        path: String,
    },
    /// Underlying SQLite / Turso engine error.
    Engine {
        /// Error message from the engine.
        message: String,
        /// Optional SQLite error code name (e.g. `SQLITE_CONSTRAINT`).
        code: Option<String>,
    },
    /// Feature not supported by the active backend or platform.
    Unsupported(String),
}

impl SqliteError {
    /// Creates an engine error with an optional error code.
    pub fn engine(message: impl Into<String>, code: Option<String>) -> Self {
        Self::Engine {
            message: message.into(),
            code,
        }
    }

    /// Creates an invalid-argument error.
    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::InvalidArgument(message.into())
    }

    /// Creates an access-denied error.
    pub fn access_denied(message: impl Into<String>, path: impl Into<String>) -> Self {
        Self::AccessDenied {
            message: message.into(),
            path: path.into(),
        }
    }

    /// Creates an unsupported-feature error.
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::Unsupported(message.into())
    }
}

impl fmt::Display for SqliteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => f.write_str("database is closed"),
            Self::InvalidArgument(msg) => f.write_str(msg),
            Self::AccessDenied { message, .. } => f.write_str(message),
            Self::Engine {
                message,
                code: Some(code),
            } => write!(f, "{code}: {message}"),
            Self::Engine {
                message,
                code: None,
            } => f.write_str(message),
            Self::Unsupported(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for SqliteError {}

/// Convenience result alias for `nsh-sqlite`.
pub type Result<T> = std::result::Result<T, SqliteError>;

#[cfg(feature = "nsh")]
impl From<SqliteError> for nsh_core::prelude::JsError {
    fn from(err: SqliteError) -> Self {
        use nsh_core::prelude::JsError;
        match err {
            SqliteError::Closed => {
                JsError::Error("database is closed".into()).with_code("ERR_SQLITE_CLOSED")
            }
            SqliteError::InvalidArgument(msg) => {
                JsError::Type(msg).with_code("ERR_SQLITE_INVALID_ARGUMENT")
            }
            SqliteError::AccessDenied { message, path } => {
                JsError::access_denied(message, "fs", path)
            }
            SqliteError::Engine { message, code } => {
                let mut js = JsError::Error(message);
                if let Some(code) = code {
                    js = js.with_code(&code);
                } else {
                    js = js.with_code("ERR_SQLITE_ERROR");
                }
                js
            }
            SqliteError::Unsupported(msg) => {
                JsError::Error(msg).with_code("ERR_SQLITE_UNSUPPORTED")
            }
        }
    }
}
