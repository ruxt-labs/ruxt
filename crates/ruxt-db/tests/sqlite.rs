use std::env;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use ruxt_db::{MigrateError, Migrator, SqlitePool, connect, connect_existing, migrate, rollback};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use tokio::{sync::Barrier, task::JoinSet};

static MIGRATOR: Migrator = ruxt_db::migrate!("./tests/migrations");

async fn table_exists(pool: &SqlitePool, name: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = ? AND type = 'table')",
    )
    .bind(name)
    .fetch_one(pool)
    .await
}

fn native_file_url(file: &Path, parameters: &str) -> String {
    let path = file.to_str().unwrap().replace('\\', "/");
    let uri = format!(
        "file:{}?{parameters}",
        utf8_percent_encode(&path, NON_ALPHANUMERIC)
    );
    format!("sqlite://{}", utf8_percent_encode(&uri, NON_ALPHANUMERIC))
}

#[tokio::test]
async fn pool_uses_the_patched_sqlite_library() -> Result<(), Box<dyn Error>> {
    let pool = connect("sqlite::memory:").await?;
    let version: String = sqlx::query_scalar("SELECT sqlite_version()")
        .fetch_one(&pool)
        .await?;
    let mut parts = version.split('.');
    let major = parts.next().unwrap().parse::<u32>()?;
    let minor = parts.next().unwrap().parse::<u32>()?;
    assert!((major, minor) >= (3, 54), "SQLite {version}");
    Ok(())
}

#[tokio::test]
async fn file_database_persists_across_pools_and_enforces_foreign_keys()
-> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("app.sqlite");
    let url = format!("sqlite://{}", path.display());
    let pool = connect(&url).await?;
    let other_pool = connect(&url).await?;
    let (first, second) = tokio::join!(migrate(&pool, &MIGRATOR), migrate(&other_pool, &MIGRATOR));
    first?;
    second?;
    other_pool.close().await;
    sqlx::query("INSERT INTO widgets (name) VALUES (?)")
        .bind("first widget")
        .execute(&pool)
        .await?;
    pool.close().await;

    let pool = connect(&url).await?;
    migrate(&pool, &MIGRATOR).await?;
    let name: String = sqlx::query_scalar("SELECT name FROM widgets")
        .fetch_one(&pool)
        .await?;
    assert_eq!(name, "first widget");
    let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&pool)
        .await?;
    assert_eq!(journal_mode, "wal");
    let error = sqlx::query("INSERT INTO widget_notes (widget_id, note) VALUES (9, 'missing')")
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(
        error
            .as_database_error()
            .unwrap()
            .is_foreign_key_violation()
    );
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn relative_file_pool_stays_in_its_start_directory() -> Result<(), Box<dyn Error>> {
    const NEXT_DIRECTORY: &str = "RUXT_DB_TEST_NEXT_DIRECTORY";
    let Some(next_directory) = env::var_os(NEXT_DIRECTORY) else {
        // The working directory is process-wide. Only this test's child may change it.
        let directory = tempfile::tempdir()?;
        let start = directory.path().join("start directory");
        let next = directory.path().join("later directory");
        fs::create_dir(&start)?;
        fs::create_dir(&next)?;
        let output = Command::new(env::current_exe()?)
            .args([
                "--exact",
                "relative_file_pool_stays_in_its_start_directory",
                "--nocapture",
            ])
            .env(NEXT_DIRECTORY, &next)
            .current_dir(&start)
            .output()?;
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(start.join("app.sqlite").is_file());
        assert!(!next.join("app.sqlite").exists());
        return Ok(());
    };

    let pool = connect("sqlite://app.sqlite").await?;
    let mut first = pool.acquire().await?;
    sqlx::raw_sql("CREATE TABLE note (body TEXT); INSERT INTO note VALUES ('original');")
        .execute(&mut *first)
        .await?;
    assert_eq!(pool.size(), 1);

    env::set_current_dir(next_directory)?;
    let mut second = pool.acquire().await?;
    let body: String = sqlx::query_scalar("SELECT body FROM note")
        .fetch_one(&mut *second)
        .await?;
    assert_eq!(body, "original");
    assert_eq!(pool.size(), 2);
    drop(first);
    drop(second);
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn concurrent_pools_can_initialize_a_cold_file() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let workers = 6;

    // A cold open can race during SQLite's switch to WAL. Use fresh files so
    // each round exercises initialization, not the already-configured path.
    for round in 0..12 {
        let file = directory.path().join(format!("cold-{round}.sqlite"));
        let url = format!("sqlite://{}", file.display());
        let barrier = Arc::new(Barrier::new(workers));
        let mut connections = JoinSet::new();
        for _ in 0..workers {
            let url = url.clone();
            let barrier = barrier.clone();
            connections.spawn(async move {
                barrier.wait().await;
                connect(&url).await
            });
        }

        let mut pools = Vec::new();
        while let Some(connection) = connections.join_next().await {
            pools.push(connection??);
        }
        assert_eq!(pools.len(), workers);
        for pool in pools {
            let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
                .fetch_one(&pool)
                .await?;
            assert_eq!(mode, "wal");
            let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
                .fetch_one(&pool)
                .await?;
            assert_eq!(foreign_keys, 1);
            pool.close().await;
        }
    }
    Ok(())
}

#[tokio::test]
async fn connect_preserves_explicit_file_modes() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("existing.sqlite");
    let url = format!("sqlite://{}", file.display());
    assert!(connect(&format!("{url}?mode=rw")).await.is_err());
    assert!(!file.exists());

    let legacy = SqlitePoolOptions::new()
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&file)
                .create_if_missing(true)
                .journal_mode(SqliteJournalMode::Delete),
        )
        .await?;
    sqlx::query("CREATE TABLE notes (id INTEGER)")
        .execute(&legacy)
        .await?;
    legacy.close().await;

    for read_only_url in [
        format!("{url}?mode=ro"),
        native_file_url(&file, "mode=ro"),
        native_file_url(&file, "immutable=On"),
    ] {
        let read_only = connect(&read_only_url).await?;
        let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&read_only)
            .await?;
        assert_eq!(mode, "delete");
        assert!(table_exists(&read_only, "notes").await?);
        assert!(
            sqlx::query("INSERT INTO notes VALUES (1)")
                .execute(&read_only)
                .await
                .is_err()
        );
        read_only.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn connect_existing_preserves_file_and_memory_modes() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let file = directory.path().join("existing.sqlite");
    let url = format!("sqlite://{}", file.display());
    let explicit_create = format!("{url}?mode=rwc");
    for missing in [&url, &explicit_create] {
        assert!(connect_existing(missing).await.is_err());
        assert!(!file.exists());
    }

    let native_create = native_file_url(&file, "mode=rwc");
    let native_file_after_memory = native_file_url(&file, "mode=memory&mode=rwc");
    for missing in [&native_create, &native_file_after_memory] {
        assert!(matches!(
            connect_existing(missing).await,
            Err(sqlx::Error::Configuration(_))
        ));
        assert!(!file.exists());
    }

    let initial = connect(&native_create).await?;
    sqlx::query("CREATE TABLE note (id INTEGER)")
        .execute(&initial)
        .await?;
    initial.close().await;

    assert!(matches!(
        connect_existing(&native_create).await,
        Err(sqlx::Error::Configuration(_))
    ));
    for existing in [explicit_create, native_file_url(&file, "mode=rw")] {
        let pool = connect_existing(&existing).await?;
        assert!(table_exists(&pool, "note").await?);
        sqlx::query("INSERT INTO note VALUES (1)")
            .execute(&pool)
            .await?;
        pool.close().await;
    }

    for memory_url in [
        "sqlite::memory:",
        "sqlite://file::memory:%3Fmode=rwc",
        "sqlite://file:%3Fmode=rwc",
        "sqlite://file:%253Amemory%253A%3Fcache=private%23fragment",
        "sqlite://file:private-ruxt-memory%3Fmode=%256demory%26cache=private",
    ] {
        let memory = connect_existing(memory_url).await?;
        assert_eq!(memory.options().get_max_connections(), 1);
        assert_eq!(memory.options().get_idle_timeout(), None);
        assert_eq!(memory.options().get_max_lifetime(), None);
        let filename: String =
            sqlx::query_scalar("SELECT file FROM pragma_database_list WHERE name = 'main'")
                .fetch_one(&memory)
                .await?;
        assert!(filename.is_empty());
        sqlx::query("CREATE TABLE memory_note (id INTEGER)")
            .execute(&memory)
            .await?;

        let isolated = connect(memory_url).await?;
        assert_eq!(isolated.options().get_max_connections(), 1);
        assert!(!table_exists(&isolated, "memory_note").await?);
        isolated.close().await;
        memory.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn rollback_uses_an_applied_target_and_can_reapply() -> Result<(), Box<dyn Error>> {
    let pool = connect("sqlite::memory:").await?;
    migrate(&pool, &MIGRATOR).await?;
    let invalid_target = rollback(&pool, &MIGRATOR, 9).await.unwrap_err();
    assert!(matches!(invalid_target, MigrateError::VersionNotPresent(9)));
    assert!(table_exists(&pool, "widget_notes").await?);

    rollback(&pool, &MIGRATOR, 1).await?;
    assert!(table_exists(&pool, "widgets").await?);
    assert!(!table_exists(&pool, "widget_notes").await?);
    assert!(rollback(&pool, &MIGRATOR, 2).await.is_err());

    rollback(&pool, &MIGRATOR, 0).await?;
    assert!(!table_exists(&pool, "widgets").await?);
    migrate(&pool, &MIGRATOR).await?;
    assert!(table_exists(&pool, "widget_notes").await?);
    Ok(())
}

#[tokio::test]
async fn failed_migration_leaves_the_previous_schema_intact() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    fs::write(
        directory.path().join("1_first.sql"),
        "CREATE TABLE first (id INTEGER);",
    )?;
    fs::write(
        directory.path().join("2_broken.sql"),
        "INSERT INTO absent VALUES (1);",
    )?;
    let migrator = Migrator::new(directory.path()).await?;
    let pool = connect("sqlite://test-schema?mode=memory&cache=private").await?;

    assert!(migrate(&pool, &migrator).await.is_err());
    assert!(!table_exists(&pool, "first").await?);
    assert!(!table_exists(&pool, "_sqlx_migrations").await?);
    Ok(())
}

#[tokio::test]
async fn migrate_rejects_late_versions_and_preserves_existing_history() -> Result<(), Box<dyn Error>>
{
    let directory = tempfile::tempdir()?;
    let migrations = directory.path().join("migrations");
    fs::create_dir(&migrations)?;
    fs::write(
        migrations.join("1_create_coordinates.sql"),
        "CREATE TABLE coordinates (x INTEGER, y INTEGER);
         INSERT INTO coordinates VALUES (1, 1);",
    )?;
    fs::write(
        migrations.join("3_change_y.sql"),
        "UPDATE coordinates SET y = y + x;",
    )?;

    let url = format!("sqlite://{}", directory.path().join("app.sqlite").display());
    let original = connect(&url).await?;
    // SQLx creates the same history table and checksums as Ruxt 0.1.0.
    Migrator::new(migrations.as_path())
        .await?
        .run(&original)
        .await?;
    original.close().await;

    fs::write(
        migrations.join("2_change_x.sql"),
        "UPDATE coordinates SET x = x + y;",
    )?;
    fs::write(
        migrations.join("4_add_marker.sql"),
        "CREATE TABLE marker (id INTEGER);",
    )?;
    let pool = connect(&url).await?;
    let full = Migrator::new(migrations.as_path()).await?;
    let error = migrate(&pool, &full).await.unwrap_err();
    assert!(matches!(error, MigrateError::VersionTooOld(2, 3)));

    let mut pending = Migrator::with_migrations(
        full.iter()
            .filter(|migration| matches!(migration.version, 2 | 4))
            .cloned()
            .collect(),
    );
    pending.set_ignore_missing(true);
    let error = migrate(&pool, &pending).await.unwrap_err();
    assert!(matches!(error, MigrateError::VersionTooOld(2, 3)));

    let coordinates: (i64, i64) = sqlx::query_as("SELECT x, y FROM coordinates")
        .fetch_one(&pool)
        .await?;
    assert_eq!(coordinates, (1, 2));
    assert!(!table_exists(&pool, "marker").await?);
    let history: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&pool)
            .await?;
    assert_eq!(history, [1, 3]);

    let mut append = Migrator::with_migrations(
        full.iter()
            .filter(|migration| migration.version == 4)
            .cloned()
            .collect(),
    );
    append.set_ignore_missing(true);
    migrate(&pool, &append).await?;
    assert!(table_exists(&pool, "marker").await?);
    let history: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&pool)
            .await?;
    assert_eq!(history, [1, 3, 4]);
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn rollback_rejects_migrations_without_a_down_script() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    fs::write(
        directory.path().join("1_first.sql"),
        "CREATE TABLE first (id INTEGER);",
    )?;
    let migrator = Migrator::new(directory.path()).await?;
    let pool = connect("sqlite::memory:").await?;
    migrate(&pool, &migrator).await?;

    let error = rollback(&pool, &migrator, 0).await.unwrap_err();
    assert!(error.to_string().contains("migration 1 has no down script"));
    assert!(table_exists(&pool, "first").await?);
    Ok(())
}

#[tokio::test]
async fn rollback_rejects_an_edited_migration_that_would_remain_applied()
-> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let first = directory.path().join("1_first.up.sql");
    fs::write(&first, "CREATE TABLE first (id INTEGER);")?;
    fs::write(
        directory.path().join("2_second.up.sql"),
        "CREATE TABLE second (id INTEGER);",
    )?;
    fs::write(
        directory.path().join("2_second.down.sql"),
        "DROP TABLE second;",
    )?;
    let pool = connect("sqlite::memory:").await?;
    let original = Migrator::new(directory.path()).await?;
    migrate(&pool, &original).await?;

    fs::write(&first, "CREATE TABLE first (id TEXT);")?;
    let edited = Migrator::new(directory.path()).await?;
    let error = rollback(&pool, &edited, 1).await.unwrap_err();
    assert!(matches!(error, MigrateError::VersionMismatch(1)));
    assert!(table_exists(&pool, "second").await?);
    Ok(())
}

#[tokio::test]
async fn migration_history_preserves_error_precedence() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    fs::write(
        directory.path().join("1_create_widgets.up.sql"),
        "CREATE TABLE widgets (id TEXT);",
    )?;
    let edited_subset = Migrator::new(directory.path()).await?;
    let pool = connect("sqlite::memory:").await?;
    migrate(&pool, &MIGRATOR).await?;

    let apply_error = migrate(&pool, &edited_subset).await.unwrap_err();
    assert!(matches!(apply_error, MigrateError::VersionMissing(2)));
    let rollback_error = rollback(&pool, &edited_subset, 0).await.unwrap_err();
    assert!(matches!(rollback_error, MigrateError::VersionMissing(2)));
    assert!(table_exists(&pool, "widget_notes").await?);
    Ok(())
}

#[tokio::test]
async fn a_failed_down_migration_leaves_the_entire_schema_intact() -> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    for (version, table, down) in [
        (1, "first", "DROP TABLE first;"),
        (2, "second", "DROP TABLE missing;"),
        (3, "third", "DROP TABLE third;"),
    ] {
        fs::write(
            directory.path().join(format!("{version}_{table}.up.sql")),
            format!("CREATE TABLE {table} (id INTEGER);"),
        )?;
        fs::write(
            directory.path().join(format!("{version}_{table}.down.sql")),
            down,
        )?;
    }
    let migrator = Migrator::new(directory.path()).await?;
    let pool = connect("sqlite::memory:").await?;
    migrate(&pool, &migrator).await?;

    let error = rollback(&pool, &migrator, 1).await.unwrap_err();
    assert!(matches!(error, MigrateError::ExecuteMigration(_, 2)));
    assert!(table_exists(&pool, "second").await?);
    assert!(table_exists(&pool, "third").await?);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await?;
    assert_eq!(count, 3);
    Ok(())
}

#[tokio::test]
async fn duplicate_migration_scripts_are_rejected_before_application() -> Result<(), Box<dyn Error>>
{
    let directory = tempfile::tempdir()?;
    fs::write(
        directory.path().join("1_first.up.sql"),
        "CREATE TABLE first (id INTEGER);",
    )?;
    fs::write(
        directory.path().join("1_first.down.sql"),
        "DROP TABLE first;",
    )?;
    fs::write(directory.path().join("1_alternate.down.sql"), "SELECT 1;")?;
    let migrator = Migrator::new(directory.path()).await?;
    let pool = connect("sqlite::memory:").await?;

    let error = migrate(&pool, &migrator).await.unwrap_err();
    assert!(error.to_string().contains("more than one down script"));
    assert!(!table_exists(&pool, "first").await?);
    assert!(!table_exists(&pool, "_sqlx_migrations").await?);
    Ok(())
}

#[tokio::test]
async fn ignore_missing_only_allows_missing_migrations_that_stay_applied()
-> Result<(), Box<dyn Error>> {
    let directory = tempfile::tempdir()?;
    let path = "2_create_widget_notes.up.sql";
    fs::write(
        directory.path().join(path),
        include_str!("migrations/2_create_widget_notes.up.sql"),
    )?;
    let mut subset = Migrator::new(directory.path()).await?;
    let pool = connect("sqlite::memory:").await?;
    migrate(&pool, &MIGRATOR).await?;

    let error = rollback(&pool, &subset, 2).await.unwrap_err();
    assert!(matches!(error, MigrateError::VersionMissing(1)));
    subset.set_ignore_missing(true);
    rollback(&pool, &subset, 2).await?;
    assert!(table_exists(&pool, "widgets").await?);
    assert!(table_exists(&pool, "widget_notes").await?);
    Ok(())
}

#[tokio::test]
async fn rollback_uses_the_migrators_configured_history_table() -> Result<(), Box<dyn Error>> {
    let mut migrator = Migrator::with_migrations(MIGRATOR.iter().cloned().collect());
    migrator.dangerous_set_table_name("\"ruxt history\"");
    let pool = connect("sqlite::memory:").await?;
    migrate(&pool, &migrator).await?;
    rollback(&pool, &migrator, 1).await?;

    assert!(table_exists(&pool, "widgets").await?);
    assert!(!table_exists(&pool, "widget_notes").await?);
    assert!(!table_exists(&pool, "_sqlx_migrations").await?);
    let version: i64 = sqlx::query_scalar("SELECT version FROM \"ruxt history\"")
        .fetch_one(&pool)
        .await?;
    assert_eq!(version, 1);
    Ok(())
}
