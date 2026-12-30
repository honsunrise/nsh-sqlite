<p align="center">
  <img src="https://raw.githubusercontent.com/honsunrise/nsh-sqlite/main/assets/hero-banner.svg" alt="nsh-sqlite — Dual-Backend Embedded SQLite Module for Native Shell" width="100%" />
</p>

<p align="center">
  <a href="https://crates.io/crates/nsh-sqlite"><img src="https://img.shields.io/crates/v/nsh-sqlite?color=a9d63f&labelColor=15161a" alt="crates.io" /></a>
  <a href="https://nsh.dev"><img src="https://img.shields.io/badge/NSH-0.12.0-a9d63f?labelColor=15161a" alt="NSH 0.12.0" /></a>
  <img src="https://img.shields.io/badge/backends-SQLite%20%7C%20Turso-4f86f7?labelColor=15161a" alt="Backends: SQLite | Turso" />
  <img src="https://img.shields.io/badge/features-WAL%20%C2%B7%20FTS5%20%C2%B7%20Immutable-2dd4bf?labelColor=15161a" alt="WAL, FTS5, Immutable" />
  <a href="https://github.com/honsunrise/nsh-sqlite/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-MIT-94a3b8?labelColor=15161a" alt="MIT License" /></a>
</p>

---

Reusable Native Shell module (`nshm`) providing embedded SQLite storage for NSH apps (TSX and Rust) with **selectable SQLite backends** behind one identical API:

- **`sqlite`** *(default)* — Official bundled SQLite via [`rusqlite`](https://crates.io/crates/rusqlite) with FTS5, WAL mode, and read-only / immutable URI opens.
- **`turso`** — Pure-Rust SQLite-compatible engine via [`turso`](https://crates.io/crates/turso) (`--no-default-features --features nsh,turso` or `--no-default-features --features turso` for pure Rust).

## Install in an NSH App

```sh
# From crates.io
nsh add nsh-sqlite

# Or from GitHub
nsh add github:honsunrise/nsh-sqlite

# Or local path dependency during development
nsh add --path ../nsh-sqlite
```

To allow file-backed databases, declare the allowed roots in `nsh.json` under `capabilities.fs` (in-memory `":memory:"` databases require no filesystem capability):

```json
{
  "capabilities": {
    "fs": {
      "read": ["${dataDir}"],
      "write": ["${dataDir}"]
    }
  }
}
```

## TSX Usage

```ts
import { backendInfo, Database } from "nsh-sqlite";

const info = backendInfo();
// { engine: "sqlite" | "turso", version: "3.50.x", fts5: true }

const db = Database.open("${dataDir}/app.sqlite", {
  wal: true,
  busyTimeoutMs: 5000,
});

db.exec(`
  CREATE TABLE IF NOT EXISTS notes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    body TEXT NOT NULL
  );
`);

const res = db.execute(
  "INSERT INTO notes (title, body) VALUES (?1, ?2)",
  ["Hello", "Stored durably in WAL mode"],
);

const row = db.queryOne("SELECT id, title, body FROM notes WHERE id = ?1", [
  res.lastInsertRowId,
]);

db.batch([
  { sql: "INSERT INTO notes (title, body) VALUES (?1, ?2)", params: ["A", "1"] },
  { sql: "INSERT INTO notes (title, body) VALUES (?1, ?2)", params: ["B", "2"] },
]);

db.pragma("user_version", 1);
db.close();
```

### Safely Reading External Databases

Open external SQLite files (for example, migrating data from another desktop app) with `readOnly: true, immutable: true` so zero writes or WAL/SHM sidecar files are created:

```ts
const legacy = Database.open("${homeDir}/Library/Application Support/other.app/data.sqlite", {
  readOnly: true,
  immutable: true,
});
const tables = legacy.query("SELECT name FROM sqlite_master WHERE type = 'table'");
legacy.close();
```

## Selecting the Backend in Rust / Cargo

| Build command | Active engine | NSH bindings |
| --- | --- | --- |
| `cargo test` / `cargo test --features sqlite` | Official SQLite (`rusqlite` bundled) | Enabled (`nsh`) |
| `cargo test --no-default-features --features sqlite` | Official SQLite (`rusqlite` bundled) | Disabled (pure Rust) |
| `cargo test --no-default-features --features turso` | Turso pure-Rust (`turso`) | Disabled (pure Rust) |
| `cargo test --no-default-features --features nsh,turso` | Turso pure-Rust (`turso`) | Enabled (`nsh`) |

## API Reference

- `backendInfo(): BackendInfo` — `{ engine: "sqlite" | "turso", version: string, fts5: boolean }`
- `Database.open(path: string, options?: OpenOptions): Database` (also `new Database(path, options?)`)
  - `OpenOptions`: `{ readOnly?: boolean; immutable?: boolean; create?: boolean; wal?: boolean; busyTimeoutMs?: number }`
- `db.isOpen: boolean`, `db.path: string`
- `db.exec(sql: string): void`
- `db.execute(sql: string, params?: SqlValue[]): { changes: number; lastInsertRowId: number }`
- `db.query(sql: string, params?: SqlValue[]): Record<string, SqlValue>[]`
- `db.queryOne(sql: string, params?: SqlValue[]): Record<string, SqlValue> | null`
- `db.begin(): void`, `db.commit(): void`, `db.rollback(): void`
- `db.batch(statements: SqlStatement[]): ExecResult[]` — atomic transaction with automatic rollback on error
- `db.pragma(name: string, value?: string | number): unknown`
- `db.close(): void` (idempotent; also automatically closed on `dispose()` or GC)

Supported `SqlValue` types: `null | number | string | boolean | Uint8Array`.

## Development

This repository uses [devenv](https://devenv.sh/) (2.x native shell) with pinned Rust, nightly `rustfmt`, `taplo`, and [`nsh-nix`](https://github.com/honsunrise/nsh-nix):

```sh
# Enter the development shell
devenv shell

# Check formatting, Clippy, both backends (SQLite and Turso), and docs
devenv shell rust-check

# Format TOML and Rust sources
devenv shell -- bash -c 'taplo format && cargo fmt --all'
```

## License

MIT
