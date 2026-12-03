//! SQLite connection defaults and migration commands for Ruxt applications.
//!
//! Use SQLx for queries and transactions. Ruxt embeds application-owned SQL
//! migrations and leaves schema design and data access to the application.
//!
//! Embed migrations with [`sqlx::migrate!`] in the application crate. Add
//! `println!("cargo:rerun-if-changed=migrations")` to its `build.rs` so that
//! Cargo rebuilds it when new migration files are added.

use std::collections::BTreeMap;
use std::ops::Bound::{Excluded, Unbounded};
use std::path::Path;
use std::time::Duration;

pub use sqlx::SqlitePool;
pub use sqlx::migrate;
pub use sqlx::migrate::{MigrateError, Migrator};

use sqlx::migrate::{AppliedMigration, Migrate, Migration};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqlitePoolOptions};
use tokio::time::{Instant, sleep, timeout_at};

// SQLite 3.54.0 is the first bundled release patched for RUSTSEC-2026-0459.
const _: () = assert!(libsqlite3_sys::SQLITE_VERSION_NUMBER >= 3_054_000);

/// SQLite file used by a generated application unless configured otherwise.
pub const DEFAULT_DATABASE_URL: &str = "sqlite://ruxt.db";

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Open a SQLite pool using a SQLx URL such as `sqlite://ruxt.db` or
/// `sqlite::memory:`. A writable file is created by default. Explicit `mode=rw`
/// and `mode=ro` URLs require an existing file.
///
/// Writable file databases use WAL. Each connection enforces foreign keys and
/// waits up to five seconds for conflicting locks. In-memory databases use one
/// connection without idle or lifetime expiration so their data stays alive.
/// With Tokio, a busy error during writable file initialization is retried
/// within the same five-second window.
pub async fn connect(database_url: &str) -> Result<SqlitePool, sqlx::Error> {
    let url = database_url.strip_prefix("sqlite:").ok_or_else(|| {
        sqlx::Error::Configuration("expected a SQLite URL beginning with 'sqlite:'".into())
    })?;
    let mut options = database_url
        .parse::<SqliteConnectOptions>()?
        .foreign_keys(true)
        .busy_timeout(BUSY_TIMEOUT);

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

    let pool_options = pool_options.max_connections(5);
    if read_only || immutable {
        return pool_options.connect_with(options).await;
    }
    options = options.journal_mode(SqliteJournalMode::Wal);
    if !explicit_mode {
        options = options.create_if_missing(true);
    }

    connect_writable_file(pool_options, options).await
}

async fn connect_writable_file(
    pool_options: SqlitePoolOptions,
    options: SqliteConnectOptions,
) -> Result<SqlitePool, sqlx::Error> {
    let deadline = Instant::now() + BUSY_TIMEOUT;
    let mut result = pool_options.clone().connect_with(options.clone()).await;
    let mut backoff = Duration::from_millis(5);

    while let Err(error) = &result {
        // SQLx reports extended SQLite codes. The low byte is the primary
        // code, which distinguishes BUSY from LOCKED and other errors.
        let primary_code = error
            .as_database_error()
            .and_then(|error| error.code())
            .and_then(|code| code.parse::<i32>().ok())
            .map(|code| code & 0xff);
        // SQLx can use another executor when downstream features enable one.
        if primary_code != Some(libsqlite3_sys::SQLITE_BUSY)
            || Instant::now() + backoff >= deadline
            || tokio::runtime::Handle::try_current().is_err()
        {
            break;
        }

        sleep(backoff).await;
        if Instant::now() >= deadline {
            break;
        }
        let Ok(next) =
            timeout_at(deadline, pool_options.clone().connect_with(options.clone())).await
        else {
            break;
        };
        result = next;
        backoff = (backoff * 2).min(Duration::from_millis(100));
    }

    result
}

/// Apply pending SQLx migrations in a single SQLite write transaction.
///
/// Pending versions must be newer than the latest applied migration.
/// Use positive version numbers and paired `*.up.sql` and `*.down.sql` files
/// for reversible migrations. Leave transaction control to Ruxt and SQLx.
pub async fn migrate(pool: &SqlitePool, migrator: &Migrator) -> Result<(), MigrateError> {
    let files_by_version = migration_index(migrator)?;
    // Take the write lock before reading migration history. SQLite does not
    // implement SQLx's advisory migration lock.
    let mut transaction = pool.begin_with("BEGIN IMMEDIATE").await?;
    for schema in migrator.create_schemas.iter() {
        transaction.create_schema_if_not_exists(schema).await?;
    }

    let table = &migrator.table_name;
    let applied = read_applied_migrations(&mut transaction, table).await?;
    // SQLx reports missing history before checking checksums.
    let mut checksum_mismatch = None;
    for recorded in &applied {
        let version = recorded.version;
        if let Some(files) = files_by_version.get(&version) {
            if files.up.is_some_and(|up| up.checksum != recorded.checksum) {
                checksum_mismatch.get_or_insert(version);
            }
        } else if !migrator.ignore_missing {
            return Err(MigrateError::VersionMissing(version));
        }
    }
    if let Some(version) = checksum_mismatch {
        return Err(MigrateError::VersionMismatch(version));
    }

    let latest = applied.last().map_or(0, |migration| migration.version);
    for (&version, _) in files_by_version.range(..latest) {
        if applied
            .binary_search_by_key(&version, |migration| migration.version)
            .is_err()
        {
            return Err(MigrateError::VersionTooOld(version, latest));
        }
    }

    for (_, files) in files_by_version.range((Excluded(latest), Unbounded)) {
        let migration = files.up.expect("migration index guarantees an up script");
        transaction
            .apply(table, &within_transaction(migration))
            .await?;
    }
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
    let applied = read_applied_migrations(&mut transaction, table).await?;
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
            // Missing history can only be ignored if it will stay applied.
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
        transaction
            .revert(table, &within_transaction(migration))
            .await?;
    }
    transaction.commit().await?;
    Ok(())
}

async fn read_applied_migrations(
    connection: &mut SqliteConnection,
    table: &str,
) -> Result<Vec<AppliedMigration>, MigrateError> {
    connection.ensure_migrations_table(table).await?;
    if let Some(version) = connection.dirty_version(table).await? {
        return Err(MigrateError::Dirty(version));
    }
    connection.list_applied_migrations(table).await
}

fn within_transaction(migration: &Migration) -> Migration {
    // The enclosing transaction covers the script and its history update.
    // Skip SQLx's nested savepoint.
    Migration {
        no_tx: true,
        ..migration.clone()
    }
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
