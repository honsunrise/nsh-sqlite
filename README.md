# nsh-sqlite

Reusable Native Shell module (`nshm`) providing embedded SQLite storage for NSH apps (TSX and Rust) with **selectable SQLite backends** behind one identical API:

- **`sqlite`** *(default)* — Official bundled SQLite via [`rusqlite`](https://crates.io/crates/rusqlite) with FTS5, WAL mode, and read-only / immutable URI opens.
- **`turso`** — Pure-Rust SQLite-compatible engine via [`turso`](https://crates.io/crates/turso) (`--no-default-features --features nsh,turso` or `--no-default-features --features turso` for pure Rust).

## Install in an NSH App

```sh
# Local path dependency
nsh add --path ../nsh-sqlite

# Or from crates.io / Git once published
nsh add nsh-sqlite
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

## License

MIT
