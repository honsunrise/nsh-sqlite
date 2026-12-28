//! Native Shell (`nshm`) bindings exposing `backendInfo()` and `Database` to TSX.

use std::path::{Component, Path, PathBuf};

use nsh_core::prelude::*;

use crate::{
    error::SqliteError,
    value::{
        BackendInfo, ExecResult, OpenOptions, PragmaResult, PragmaValue, SqlRow, SqlStatement,
        SqlValue,
    },
};

/// Top-level module functions exported from `"nsh-sqlite"`.
#[module]
pub struct SqliteModule;

#[module(flat)]
impl SqliteModule {
    /// Returns metadata about the active SQLite backend (`engine`, `version`, and `fts5` support).
    pub fn backend_info() -> BackendInfo {
        crate::backend_info()
    }
}

/// A SQLite / Turso database connection managed in Rust and exposed to TSX.
#[class]
pub struct Database {
    inner: crate::Database,
}

#[class]
impl Database {
    /// Opens a SQLite database at `path` (or `":memory:"`) with optional configuration.
    ///
    /// File paths support NSH placeholders such as `${dataDir}` and `${homeDir}` and are checked
    /// against `capabilities.fs.read` (for `readOnly` / `immutable` opens) or
    /// `capabilities.fs.write` (for writable opens).
    pub fn new(
        path: String,
        options: Option<OpenOptions>,
        sys: System,
    ) -> std::result::Result<Self, JsError> {
        Self::open(path, options, sys)
    }

    /// Opens a SQLite database at `path` (or `":memory:"`) with optional configuration.
    ///
    /// File paths support NSH placeholders such as `${dataDir}` and `${homeDir}` and are checked
    /// against `capabilities.fs.read` (for `readOnly` / `immutable` opens) or
    /// `capabilities.fs.write` (for writable opens).
    pub fn open(
        path: String,
        options: Option<OpenOptions>,
        sys: System,
    ) -> std::result::Result<Self, JsError> {
        let opts = options.unwrap_or_default();
        let read_only = opts.read_only.unwrap_or(false) || opts.immutable.unwrap_or(false);
        let resolved = authorize_path(&sys, &path, !read_only)?;
        let inner = crate::Database::open(&resolved, opts)?;
        Ok(Self { inner })
    }

    /// Whether the underlying database connection is currently open.
    #[getter]
    pub fn is_open(&self) -> bool {
        self.inner.is_open()
    }

    /// The path (or `":memory:"`) used to open this database.
    #[getter]
    pub fn path(&self) -> String {
        self.inner.path().to_owned()
    }

    /// Executes one or more SQL statements without returning rows.
    pub fn exec(&mut self, sql: String) -> std::result::Result<(), JsError> {
        self.inner.exec(&sql).map_err(Into::into)
    }

    /// Executes a parameterized SQL statement and returns `{ changes, lastInsertRowId }`.
    pub fn execute(
        &mut self,
        sql: String,
        params: Option<Vec<SqlValue>>,
    ) -> std::result::Result<ExecResult, JsError> {
        let slice = params.as_deref().unwrap_or(&[]);
        self.inner.execute(&sql, slice).map_err(Into::into)
    }

    /// Executes a parameterized query and returns all matching rows.
    pub fn query(
        &mut self,
        sql: String,
        params: Option<Vec<SqlValue>>,
    ) -> std::result::Result<Vec<SqlRow>, JsError> {
        let slice = params.as_deref().unwrap_or(&[]);
        self.inner.query(&sql, slice).map_err(Into::into)
    }

    /// Executes a parameterized query and returns the first row, or `null` if none matched.
    pub fn query_one(
        &mut self,
        sql: String,
        params: Option<Vec<SqlValue>>,
    ) -> std::result::Result<Option<SqlRow>, JsError> {
        let slice = params.as_deref().unwrap_or(&[]);
        self.inner.query_one(&sql, slice).map_err(Into::into)
    }

    /// Begins a SQL transaction (`BEGIN`).
    pub fn begin(&mut self) -> std::result::Result<(), JsError> {
        self.inner.begin().map_err(Into::into)
    }

    /// Commits the active SQL transaction (`COMMIT`).
    pub fn commit(&mut self) -> std::result::Result<(), JsError> {
        self.inner.commit().map_err(Into::into)
    }

    /// Rolls back the active SQL transaction (`ROLLBACK`).
    pub fn rollback(&mut self) -> std::result::Result<(), JsError> {
        self.inner.rollback().map_err(Into::into)
    }

    /// Executes multiple parameterized statements atomically inside a single transaction.
    ///
    /// Rolls back automatically if any statement fails.
    pub fn batch(
        &mut self,
        statements: Vec<SqlStatement>,
    ) -> std::result::Result<Vec<ExecResult>, JsError> {
        self.inner.batch(&statements).map_err(Into::into)
    }

    /// Reads or updates a SQLite `PRAGMA` safely.
    pub fn pragma(
        &mut self,
        name: String,
        value: Option<PragmaValue>,
    ) -> std::result::Result<PragmaResult, JsError> {
        self.inner.pragma(&name, value.as_ref()).map_err(Into::into)
    }

    /// Closes the database connection cleanly (idempotent).
    pub fn close(&mut self) -> std::result::Result<(), JsError> {
        self.inner.close().map_err(Into::into)
    }
}

/// Validates and resolves `path` against NSH's filesystem capabilities (`capabilities.fs`).
fn authorize_path(sys: &System, path: &str, write: bool) -> std::result::Result<String, JsError> {
    if path == ":memory:" {
        return Ok(":memory:".to_owned());
    }
    if path.is_empty() || path.contains('\0') {
        return Err(SqliteError::invalid_argument("invalid database path").into());
    }
    if !nsh_core::access::native_files(sys.os) {
        return Err(SqliteError::unsupported(
            "native SQLite files are unavailable on this platform; use \":memory:\"",
        )
        .into());
    }

    let data_dir = sys.data_dir.clone().unwrap_or_default();
    let requested = expand_requested_path(sys, path, &data_dir)?;

    let declared_roots = if write {
        &sys.access.declared.fs.write
    } else {
        &sys.access.declared.fs.read
    };

    let resolve_pair = |raw: &str| -> Option<(PathBuf, PathBuf)> {
        let root = sys.paths.resolve_root(raw, &data_dir).ok()?;
        let lex = lexical(&root);
        let real = nsh_core::access::canonicalize(&lex).unwrap_or_else(|_| lex.clone());
        Some((lex, real))
    };

    let host_roots: Option<Vec<(PathBuf, PathBuf)>> = sys.access.granted.as_ref().map(|host| {
        let grants = if write { &host.fs.write } else { &host.fs.read };
        grants.iter().filter_map(|r| resolve_pair(r)).collect()
    });

    for raw in declared_roots {
        let Some(root) = resolve_pair(raw) else {
            continue;
        };
        let candidate = if requested.is_absolute() {
            lexical(&requested)
        } else {
            lexical(&root.1.join(&requested))
        };
        let Some(relative) = in_root(&candidate, &root) else {
            continue;
        };

        let mut base = root.1.clone();
        let mut rel = relative;
        if let Some(host) = &host_roots {
            let Some((h_root, h_rel)) = host
                .iter()
                .find_map(|h| in_root(&candidate, h).map(|r| (h, r)))
            else {
                continue;
            };
            if inside(&h_root.1, &root.1).is_some() {
                base = h_root.1.clone();
                rel = h_rel;
            }
        }

        let target = base.join(&rel);
        verify_no_symlink_escape(&base, &target, path, write)?;
        return Ok(target.to_string_lossy().into_owned());
    }

    let what = if write { "write" } else { "read" };
    Err(SqliteError::access_denied(
        format!("sqlite {what} of `{path}` is not granted by capabilities.fs.{what}"),
        path,
    )
    .into())
}

fn expand_requested_path(
    sys: &System,
    path: &str,
    data_dir: &Path,
) -> std::result::Result<PathBuf, JsError> {
    if !path.starts_with("${") {
        return Ok(PathBuf::from(path));
    }
    sys.paths.resolve_root(path, data_dir).or_else(|error| {
        let (head, tail) = path.split_at(path.find('}').map_or(path.len(), |end| end + 1));
        let climbs = tail.split('/').any(|part| part == "..");
        match sys.paths.resolve_root(head, data_dir) {
            Ok(anchor) if climbs && tail.starts_with('/') && !tail.contains(['\0', '*']) => {
                Ok(anchor.join(
                    tail.split('/')
                        .filter(|part| !part.is_empty())
                        .collect::<PathBuf>(),
                ))
            }
            _ => Err(JsError::Type(error)),
        }
    })
}

/// Ensures neither the existing target file nor its deepest existing ancestor escapes `root` via symlinks.
fn verify_no_symlink_escape(
    root: &Path,
    target: &Path,
    original_path: &str,
    write: bool,
) -> std::result::Result<(), JsError> {
    // When `root` itself does not exist yet (for example, a brand-new app's `${dataDir}` on
    // first launch), lexical containment inside `root` has already been enforced by `in_root`
    // and no files exist beneath `root` that could be symlinks.
    if !root.exists() {
        return Ok(());
    }
    let real_root = nsh_core::access::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut probe = Some(target);
    while let Some(cur) = probe {
        if cur.exists() {
            let real = nsh_core::access::canonicalize(cur).map_err(JsError::from)?;
            if inside(&real, &real_root).is_none() {
                let what = if write { "write" } else { "read" };
                return Err(SqliteError::access_denied(
                    format!("`{original_path}` leads out of the roots capabilities.fs.{what} grants"),
                    original_path,
                )
                .into());
            }
            break;
        }
        if cur == root {
            break;
        }
        probe = cur.parent();
    }
    Ok(())
}

/// Lexically normalizes `.` and `..` components without touching disk.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    out.components().next_back(),
                    None | Some(Component::RootDir | Component::Prefix(_))
                ) {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Returns `path` relative to `root` if `path` is inside `root`.
fn inside(path: &Path, root: &Path) -> Option<PathBuf> {
    path.strip_prefix(root).ok().map(Path::to_path_buf)
}

/// Checks containment against both the expanded root and its canonicalized form.
fn in_root(path: &Path, (expanded, canonical): &(PathBuf, PathBuf)) -> Option<PathBuf> {
    inside(path, canonical).or_else(|| inside(path, expanded))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use nsh_core::{
        access::{Access, Capabilities, FileGrants, TrustedPaths},
        element::{Quotas, System},
    };

    use super::*;

    fn test_system(root: &Path, read: Vec<&str>, write: Vec<&str>) -> System {
        let mut caps = Capabilities::default();
        caps.fs = FileGrants::default();
        caps.fs.read = read.into_iter().map(str::to_owned).collect();
        caps.fs.write = write.into_iter().map(str::to_owned).collect();
        let mut access = Access::all();
        access.declared = caps;
        let mut paths = TrustedPaths::default();
        paths.plugin_dir = Some(root.to_path_buf());
        paths.home_dir = Some(root.to_path_buf());
        paths.cache_dir = Some(root.join("cache"));
        System::new(
            Arc::new(access),
            Some(root.join("data")),
            paths,
            Quotas::default(),
        )
    }

    #[test]
    fn memory_database_requires_no_fs_grant() {
        let dir = tempfile::tempdir().unwrap();
        let sys = test_system(dir.path(), vec![], vec![]);
        assert_eq!(authorize_path(&sys, ":memory:", true).unwrap(), ":memory:");
        assert_eq!(authorize_path(&sys, ":memory:", false).unwrap(), ":memory:");
    }

    #[test]
    fn capability_checks_enforce_read_write_roots_and_block_escape() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        std::fs::create_dir_all(dir.path().join("readonly")).unwrap();

        let sys = test_system(
            dir.path(),
            vec!["${dataDir}", "${homeDir}/readonly"],
            vec!["${dataDir}"],
        );

        // Writable inside ${dataDir} succeeds
        let ok_write = authorize_path(&sys, "${dataDir}/opencode.sqlite", true).unwrap();
        assert!(ok_write.ends_with("opencode.sqlite"));

        // Read-only inside ${homeDir}/readonly succeeds, writable rejected
        let ok_ro = authorize_path(&sys, "${homeDir}/readonly/drafts.sqlite", false).unwrap();
        assert!(ok_ro.ends_with("drafts.sqlite"));
        assert!(authorize_path(&sys, "${homeDir}/readonly/drafts.sqlite", true).is_err());

        // Path traversal escaping ${dataDir} rejected
        assert!(authorize_path(&sys, "${dataDir}/../escape.sqlite", true).is_err());
        assert!(authorize_path(&sys, "/etc/passwd", false).is_err());
    }

    #[test]
    fn fresh_install_allows_missing_data_dir_root() {
        let dir = tempfile::tempdir().unwrap();
        // Deliberately do NOT pre-create `dir.path().join("data")` — simulates first launch
        let sys = test_system(dir.path(), vec!["${dataDir}"], vec!["${dataDir}"]);
        let resolved = authorize_path(&sys, "${dataDir}/opencode.sqlite", true).unwrap();
        assert!(resolved.ends_with("opencode.sqlite"));
    }

    #[test]
    fn cache_dir_placeholder_is_authorized_when_granted() {
        let dir = tempfile::tempdir().unwrap();
        let sys = test_system(dir.path(), vec!["${cacheDir}"], vec!["${cacheDir}"]);
        let resolved = authorize_path(&sys, "${cacheDir}/index.sqlite", true).unwrap();
        assert!(resolved.ends_with("index.sqlite"));
        assert!(authorize_path(&sys, "${cacheDir}/../escape.sqlite", true).is_err());
    }

    #[test]
    fn native_module_registry_exports_sqlite_api() {
        let desc = nsh_core::element::description::Description::of(&[crate::registry()]);
        assert_eq!(desc.sets.len(), 1);
        let set = &desc.sets[0];
        assert_eq!(set.specifier, "nsh-sqlite");
        assert!(set.exports.iter().any(|e| e.name == "backendInfo"));
        assert!(set.exports.iter().any(|e| e.name == "Database"));
    }
}
