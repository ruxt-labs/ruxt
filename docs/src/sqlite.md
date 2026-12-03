# SQLite and migrations

`ruxt-db` opens a `SqlitePool` and applies SQL migrations. Use SQLx for queries, application transactions, and data models.

## Connect to SQLite

Add `ruxt-db` as a [local dependency](install.md#add-the-library). Add SQLx to the application manifest to use queries and `sqlx::migrate!`.

```toml
[dependencies]
ruxt-db = { path = "../ruxt/crates/ruxt-db" }
sqlx = { version = "0.9.1", default-features = false, features = ["runtime-tokio", "sqlite", "migrate", "macros"] }
```

Call `ruxt_db::connect(url).await?` to open a pool.

| URL | Behavior |
| --- | --- |
| `sqlite://ruxt.db` | Resolves the file relative to the working directory. Ruxt creates a writable file if needed. |
| `sqlite::memory:` | Opens a separate in-memory database with one connection. Use it for isolated tests. |
| `sqlite://ruxt.db?mode=rw` | Opens an existing file for reading and writing. |
| `sqlite://ruxt.db?mode=ro` | Opens an existing file in read-only mode. |

Ruxt enables WAL for a writable file-backed database. Each connection enforces foreign keys and can wait up to five seconds for a lock. On Tokio, Ruxt retries `SQLITE_BUSY` from writable file initialization within that five-second window. A file-backed pool has up to five connections. Use a writable file for `serve` and migration commands. [SQLite busy-handler behavior](https://www.sqlite.org/c3ref/busy_handler.html)

## Embed the SQL

Put `<version>_<name>.up.sql` and `<version>_<name>.down.sql` under `migrations/`. The `up` file applies the change, and the `down` file describes the reverse operation. Use the same positive version number for both files. The build embeds both files in the application.

```rust
use ruxt_db::Migrator;

pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");
```

Add `build.rs` to the application package so Cargo picks up both changes to existing SQL files and new files.

```rust
{{#include ../examples/build.rs}}
```

The generated project includes this setup. Once you apply a migration, use a new pair of files for the next schema change. Checksums depend on the SQL file contents, including line endings. [Migration example](tutorials/tag-migration.md)

## Apply and roll back

`ruxt_db::migrate(&pool, &MIGRATOR)` applies pending migrations. Each pending version must be newer than the latest applied migration. For example, if version `3` is already applied and you add version `2`, Ruxt returns `MigrateError::VersionTooOld(2, 3)` before running any scripts. Assign higher numbers to pending migrations before deploying them. Keep the filenames and SQL of applied migrations so existing databases retain their recorded versions and checksums.

`ruxt_db::rollback(&pool, &MIGRATOR, version)` rolls back applied migrations above `version` in reverse order. Version `0` rolls back every applied migration. A positive rollback target must refer to an embedded and already applied migration.

Ruxt checks migration history and checksums before rolling back. Each version being rolled back needs a `down` file. Each apply or rollback operation runs in a single SQLite transaction with a write lock. Leave transaction management to Ruxt and SQLx.

Rollback runs the SQL you wrote. For example, `DROP TABLE` removes the table and its rows. For a deployed service, take a consistent backup before changing the schema. After a rollback, the next `serve` command reapplies pending migrations embedded in its binary. [Application commands](cli.md#application-commands) · [SQLite backups](https://www.sqlite.org/backup.html)

## Foreign keys during schema changes

SQLite ignores changes to `PRAGMA foreign_keys` inside a transaction. Ruxt starts its transaction before running each batch, so `PRAGMA foreign_keys = OFF` in a script leaves enforcement active. Dropping a referenced table can still cascade to dependent rows.

Prefer native `ALTER TABLE` operations for changes they support, and test that both directions of the migration preserve dependent rows. Rebuilds that require switching foreign-key enforcement need a separate SQLite maintenance operation with the setting applied before the transaction. [SQLite foreign key enforcement](https://www.sqlite.org/foreignkeys.html#fk_enable) · [SQLite table rebuild procedure](https://www.sqlite.org/lang_altertable.html#otheralter)
