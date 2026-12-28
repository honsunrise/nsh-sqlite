//! Backend-parity integration test suite for `nsh-sqlite`.
//!
//! Runs identically against both `--features sqlite` (`rusqlite`) and
//! `--no-default-features --features turso` (`turso`).

use nsh_sqlite::{
    Database, OpenOptions, PragmaResult, PragmaValue, SqlStatement, SqlValue, SqliteError, backend_info,
};

#[test]
fn backend_info_matches_active_feature() {
    let info = backend_info();
    assert!(!info.version.is_empty(), "version must be non-empty");
    #[cfg(feature = "sqlite")]
    {
        assert_eq!(info.engine, "sqlite");
        assert!(info.fts5, "bundled rusqlite should support FTS5");
    }
    #[cfg(all(not(feature = "sqlite"), feature = "turso"))]
    {
        assert_eq!(info.engine, "turso");
    }
}

#[test]
fn crud_types_and_blobs_in_memory() {
    let mut db = Database::open_in_memory().expect("open :memory:");
    assert!(db.is_open());
    assert_eq!(db.path(), ":memory:");

    db.exec(
        "CREATE TABLE items (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            score REAL,
            active INTEGER,
            payload BLOB,
            note TEXT
        );",
    )
    .expect("create table");

    let blob = vec![0u8, 1, 2, 127, 128, 255];
    let inserted = db
        .execute(
            "INSERT INTO items (name, score, active, payload, note) VALUES (?1, ?2, ?3, ?4, ?5)",
            &[
                SqlValue::from("alpha"),
                SqlValue::from(3.25_f64),
                SqlValue::from(true),
                SqlValue::from(blob.clone()),
                SqlValue::Null,
            ],
        )
        .expect("insert row");
    assert_eq!(inserted.changes, 1);
    assert_eq!(inserted.last_insert_row_id, 1);

    let row = db
        .query_one(
            "SELECT id, name, score, active, payload, note FROM items WHERE id = ?1",
            &[SqlValue::from(1)],
        )
        .expect("query_one")
        .expect("row must exist");

    assert_eq!(row.get("id").and_then(SqlValue::as_i64), Some(1));
    assert_eq!(row.get("name").and_then(SqlValue::as_str), Some("alpha"));
    assert_eq!(row.get("score").and_then(SqlValue::as_f64), Some(3.25));
    assert_eq!(row.get("active").and_then(SqlValue::as_i64), Some(1));
    assert_eq!(row.get("payload").and_then(SqlValue::as_bytes), Some(blob.as_slice()));
    assert!(row.get("note").is_some_and(SqlValue::is_null));

    let none = db
        .query_one("SELECT id FROM items WHERE id = ?1", &[SqlValue::from(999)])
        .expect("query_one empty");
    assert!(none.is_none());

    let updated = db
        .execute(
            "UPDATE items SET name = ?1, active = ?2 WHERE id = ?3",
            &[SqlValue::from("beta"), SqlValue::from(false), SqlValue::from(1)],
        )
        .expect("update");
    assert_eq!(updated.changes, 1);

    let rows = db
        .query("SELECT name, active FROM items", &[])
        .expect("query all");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get("name").and_then(SqlValue::as_str), Some("beta"));
    assert_eq!(rows[0].get("active").and_then(SqlValue::as_i64), Some(0));

    let deleted = db
        .execute("DELETE FROM items WHERE id = ?1", &[SqlValue::from(1)])
        .expect("delete");
    assert_eq!(deleted.changes, 1);
    assert!(db.query("SELECT id FROM items", &[]).expect("empty").is_empty());
}

#[test]
fn transactions_commit_rollback_and_atomic_batch() {
    let mut db = Database::open_in_memory().expect("open");
    db.exec("CREATE TABLE kv (k TEXT PRIMARY KEY, v TEXT NOT NULL);")
        .expect("create kv");

    // Commit
    db.begin().expect("begin");
    db.execute(
        "INSERT INTO kv (k, v) VALUES (?1, ?2)",
        &[SqlValue::from("a"), SqlValue::from("1")],
    )
    .expect("insert a");
    db.commit().expect("commit");
    assert_eq!(
        db.query_one("SELECT v FROM kv WHERE k = 'a'", &[])
            .unwrap()
            .and_then(|r| r.get("v").and_then(SqlValue::as_str).map(str::to_owned)),
        Some("1".to_owned())
    );

    // Rollback
    db.begin().expect("begin");
    db.execute(
        "INSERT INTO kv (k, v) VALUES (?1, ?2)",
        &[SqlValue::from("b"), SqlValue::from("2")],
    )
    .expect("insert b");
    db.rollback().expect("rollback");
    assert!(
        db.query_one("SELECT v FROM kv WHERE k = 'b'", &[])
            .unwrap()
            .is_none()
    );

    // Atomic batch success
    let results = db
        .batch(&[
            SqlStatement {
                sql: "INSERT INTO kv (k, v) VALUES (?1, ?2)".into(),
                params: Some(vec![SqlValue::from("c"), SqlValue::from("3")]),
            },
            SqlStatement {
                sql: "INSERT INTO kv (k, v) VALUES (?1, ?2)".into(),
                params: Some(vec![SqlValue::from("d"), SqlValue::from("4")]),
            },
        ])
        .expect("batch commit");
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].changes, 1);
    assert_eq!(results[1].changes, 1);

    // Atomic batch rollback on PRIMARY KEY violation
    let err = db
        .batch(&[
            SqlStatement {
                sql: "INSERT INTO kv (k, v) VALUES (?1, ?2)".into(),
                params: Some(vec![SqlValue::from("e"), SqlValue::from("5")]),
            },
            SqlStatement {
                sql: "INSERT INTO kv (k, v) VALUES (?1, ?2)".into(),
                params: Some(vec![SqlValue::from("a"), SqlValue::from("duplicate")]),
            },
        ])
        .expect_err("duplicate key must fail batch");
    assert!(matches!(err, SqliteError::Engine { .. }));
    assert!(
        db.query_one("SELECT v FROM kv WHERE k = 'e'", &[])
            .unwrap()
            .is_none(),
        "first statement in failed batch must be rolled back"
    );
}

#[test]
fn pragma_read_write_and_injection_guard() {
    let mut db = Database::open_in_memory().expect("open");
    db.pragma("user_version", Some(&PragmaValue::from(7)))
        .expect("set user_version");
    let uv = db.pragma("user_version", None).expect("get user_version");
    assert_eq!(uv, PragmaResult::Scalar(SqlValue::Integer(7)));

    // Guard against SQL injection via PRAGMA name or value
    assert!(matches!(
        db.pragma("user_version; DROP TABLE foo", None),
        Err(SqliteError::InvalidArgument(_))
    ));
    assert!(matches!(
        db.pragma("journal_mode", Some(&PragmaValue::from("WAL; DROP TABLE foo"))),
        Err(SqliteError::InvalidArgument(_))
    ));
}

#[test]
fn file_wal_readonly_immutable_and_close_semantics() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("nested").join("store.sqlite");
    let db_path_str = db_path.to_string_lossy().into_owned();

    // Writable open creates parent dir + DB with WAL enabled
    {
        let mut db = Database::open(
            &db_path_str,
            OpenOptions {
                wal: Some(true),
                create: Some(true),
                ..Default::default()
            },
        )
        .expect("open writable");
        db.exec("CREATE TABLE state (k TEXT PRIMARY KEY, v TEXT NOT NULL);")
            .expect("create");
        db.execute(
            "INSERT INTO state (k, v) VALUES (?1, ?2)",
            &[SqlValue::from("hello"), SqlValue::from("world")],
        )
        .expect("insert");

        let jm = db.pragma("journal_mode", None).expect("journal_mode");
        if let PragmaResult::Scalar(SqlValue::Text(mode)) = jm {
            assert_eq!(mode.to_ascii_lowercase(), "wal");
        }

        // Idempotent close & post-close error
        db.close().expect("close 1");
        assert!(!db.is_open());
        db.close().expect("close 2 is idempotent");
        assert!(matches!(db.exec("SELECT 1"), Err(SqliteError::Closed)));
    }

    // Read-only open reads persisted rows and rejects writes
    {
        let mut ro = Database::open(
            &db_path_str,
            OpenOptions {
                read_only: Some(true),
                ..Default::default()
            },
        )
        .expect("open read-only");
        let row = ro
            .query_one("SELECT v FROM state WHERE k = ?1", &[SqlValue::from("hello")])
            .expect("read")
            .expect("row");
        assert_eq!(row.get("v").and_then(SqlValue::as_str), Some("world"));
        assert!(
            ro.execute("INSERT INTO state (k, v) VALUES ('x', 'y')", &[])
                .is_err(),
            "read-only connection must reject writes"
        );
    }

    // Immutable open reads persisted rows safely without modifying files
    {
        let mut imm = Database::open(
            &db_path_str,
            OpenOptions {
                read_only: Some(true),
                immutable: Some(true),
                ..Default::default()
            },
        )
        .expect("open immutable");
        let row = imm
            .query_one("SELECT v FROM state WHERE k = ?1", &[SqlValue::from("hello")])
            .expect("read immutable")
            .expect("row");
        assert_eq!(row.get("v").and_then(SqlValue::as_str), Some("world"));
        assert!(
            imm.execute("INSERT INTO state (k, v) VALUES ('z', 'w')", &[])
                .is_err(),
            "immutable connection must reject writes"
        );
    }

    // Opening a missing file read-only returns a clean error (never panics)
    let missing = dir.path().join("does-not-exist.sqlite");
    assert!(
        Database::open(
            missing.to_string_lossy().into_owned(),
            OpenOptions {
                read_only: Some(true),
                ..Default::default()
            },
        )
        .is_err()
    );

    // Invalid SQL returns a clean error (never panics)
    let mut mem = Database::open_in_memory().expect("open");
    assert!(matches!(mem.exec("SELECT FROM WHERE ???"), Err(SqliteError::Engine { .. })));
}

#[test]
fn fts5_search_when_supported() {
    let info = backend_info();
    if !info.fts5 {
        return;
    }

    let mut db = Database::open_in_memory().expect("open");
    db.exec("CREATE VIRTUAL TABLE docs USING fts5(title, body);")
        .expect("create fts5 table");
    db.execute(
        "INSERT INTO docs (title, body) VALUES (?1, ?2)",
        &[
            SqlValue::from("OpenCode NSH"),
            SqlValue::from("Durable SQLite WAL storage with fast full-text search"),
        ],
    )
    .expect("insert 1");
    db.execute(
        "INSERT INTO docs (title, body) VALUES (?1, ?2)",
        &[
            SqlValue::from("Unrelated"),
            SqlValue::from("Banana smoothie recipe"),
        ],
    )
    .expect("insert 2");

    let hits = db
        .query(
            "SELECT title FROM docs WHERE docs MATCH ?1",
            &[SqlValue::from("durable AND sqlite")],
        )
        .expect("fts5 query");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].get("title").and_then(SqlValue::as_str), Some("OpenCode NSH"));
}
