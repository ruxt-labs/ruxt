//! SQLite connection defaults and migration commands for Ruxt applications.
//!
//! Use SQLx for queries and transactions. Ruxt embeds application-owned SQL
//! migrations and leaves schema design and data access to the application.
//!
//! Embed migrations with [`sqlx::migrate!`] in the application crate. Add
//! `println!("cargo:rerun-if-changed=migrations")` to its `build.rs` so that
//! Cargo rebuilds it when new migration files are added.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

pub use sqlx::SqlitePool;
pub use sqlx::migrate;
pub use sqlx::migrate::{MigrateError, Migrator};

use sqlx::migrate::{Migrate, Migration};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};

// SQLite 3.54.0 is the first bundled release patched for RUSTSEC-2026-0459.
const _: () = assert!(libsqlite3_sys::SQLITE_VERSION_NUMBER >= 3_054_000);

/// SQLite file used by a generated application unless configured otherwise.
pub const DEFAULT_DATABASE_URL: &str = "sqlite://ruxt.db";

/// Open a SQLite pool using a SQLx URL such as `sqlite://ruxt.db` or
/// `sqlite::memory:`. A writable file is created by default. Explicit `mode=rw`
/// and `mode=ro` URLs require an existing file.
///
/// Writable file databases use WAL. Each connection enforces foreign keys and
/// waits up to five seconds for conflicting locks. In-memory databases use one
/// connection without idle or lifetime expiration so their data stays alive.
pub async fn connect(database_url: &str) -> Result<SqlitePool, sqlx::Error> {
    let url = database_url.strip_prefix("sqlite:").ok_or_else(|| {
        sqlx::Error::Configuration("expected a SQLite URL beginning with 'sqlite:'".into())
    })?;
    let mut options = database_url
        .parse::<SqliteConnectOptions>()?
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));

    let url = url.trim_prefix("//");
    let (filename, parameters) = url.split_once('?').unwrap_or((url, ""));
    let mut ephemeral = filename == ":memory:"
        || options.get_filename().as_os_str().is_empty()
        || options.get_filename() == Path::new(":memory:")
        || options.get_filename() == Path::new("file::memory:");
    let mut read_only = false;
    let mut explicit_mode = false;
    let mut immutable = false;
    for (name, value) in form_urlencoded::parse(parameters.as_bytes()) {
        match (name.as_ref(), value.as_ref()) {
            ("mode", value) => {
                explicit_mode = true;
                ephemeral |= value == "memory";
                read_only |= value == "ro";
            }
            ("immutable", value) => immutable = matches!(value, "true" | "1"),
            _ => {}
        }
    }

    let pool_options = SqlitePoolOptions::new();
    if ephemeral {
        return pool_options
            .max_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .test_before_acquire(false)
            .connect_with(options)
            .await;
    }

    if !read_only && !immutable {
        options = options.journal_mode(SqliteJournalMode::Wal);
        if !explicit_mode {
            options = options.create_if_missing(true);
        }
    }
    pool_options.max_connections(5).connect_with(options).await
}

/// Apply pending SQLx migrations in a single SQLite write transaction.
///
/// Use positive version numbers and paired `*.up.sql` and `*.down.sql` files
/// for reversible migrations. Leave transaction control to Ruxt and SQLx.
pub async fn migrate(pool: &SqlitePool, migrator: &Migrator) -> Result<(), MigrateError> {
    migration_index(migrator)?;
    // Take the write lock before reading migration history. SQLite does not
    // implement SQLx's advisory migration lock.
    let mut transaction = pool.begin_with("BEGIN IMMEDIATE").await?;
    migrator.run(&mut *transaction).await?;
    transaction.commit().await?;
    Ok(())
}

/// Undo every applied migration above `target_version` in a single write
/// transaction. Version `0` rolls back all applied migrations.
///
/// A positive target must exist and already be applied. Every migration being
/// undone must supply a down migration. Applied checksums are checked before
/// running any down scripts, including migrations that will remain applied.
pub async fn rollback(
    pool: &SqlitePool,
    migrator: &Migrator,
    target_version: i64,
) -> Result<(), MigrateError> {
    let files_by_version = migration_index(migrator)?;
    if target_version != 0 && !files_by_version.contains_key(&target_version) {
        return Err(MigrateError::VersionNotPresent(target_version));
    }

    let mut transaction = pool.begin_with("BEGIN IMMEDIATE").await?;
    let table = &migrator.table_name;
    transaction.ensure_migrations_table(table).await?;
    if let Some(version) = transaction.dirty_version(table).await? {
        return Err(MigrateError::Dirty(version));
    }

    let applied = transaction.list_applied_migrations(table).await?;
    if target_version != 0
        && !applied
            .iter()
            .any(|migration| migration.version == target_version)
    {
        return Err(MigrateError::Source(
            format!("rollback target migration {target_version} has not been applied").into(),
        ));
    }

    let mut undo = Vec::new();
    // SQLx returns applied migrations in ascending order. Plan and validate
    // under the SQLite write lock before running any down script.
    for recorded in applied.iter().rev() {
        let version = recorded.version;
        let Some(files) = files_by_version.get(&version) else {
            // Preserve SQLx's opt-in for missing history that will stay applied.
            if migrator.ignore_missing && version <= target_version {
                continue;
            }
            return Err(MigrateError::VersionMissing(version));
        };
        if files.up.is_some_and(|up| up.checksum != recorded.checksum) {
            return Err(MigrateError::VersionMismatch(version));
        }
        if version > target_version {
            let down = files.down.ok_or_else(|| {
                MigrateError::Source(format!("migration {version} has no down script").into())
            })?;
            undo.push(down);
        }
    }

    for migration in undo {
        // The enclosing transaction already covers the script and its history
        // update. Tell SQLx's revert to skip its nested savepoint.
        let migration = Migration {
            no_tx: true,
            ..migration.clone()
        };
        transaction.revert(table, &migration).await?;
    }
    transaction.commit().await?;
    Ok(())
}

#[derive(Default)]
struct MigrationFiles<'a> {
    up: Option<&'a Migration>,
    down: Option<&'a Migration>,
}

fn migration_index(migrator: &Migrator) -> Result<BTreeMap<i64, MigrationFiles<'_>>, MigrateError> {
    let mut versions = BTreeMap::<i64, MigrationFiles<'_>>::new();
    for migration in migrator.iter() {
        let version = migration.version;
        if version <= 0 {
            return Err(MigrateError::Source(
                format!("migration version {version} must be positive").into(),
            ));
        }
        let files = versions.entry(version).or_default();
        let (slot, direction) = if migration.migration_type.is_up_migration() {
            (&mut files.up, "up")
        } else {
            (&mut files.down, "down")
        };
        if slot.replace(migration).is_some() {
            return Err(MigrateError::Source(
                format!("migration {version} has more than one {direction} script").into(),
            ));
        }
    }
    if let Some((&version, _)) = versions.iter().find(|(_, files)| files.up.is_none()) {
        return Err(MigrateError::Source(
            format!("migration {version} has a down script without an up script").into(),
        ));
    }
    Ok(versions)
}
