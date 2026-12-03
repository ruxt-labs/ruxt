use std::fs;
use std::process::{Command, Output, Stdio};

use anyhow::Result;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ruxt"))
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn new_creates_a_project_with_default_paths() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("daily-notes");
    assert_success(&cli().arg("new").arg(&path).output()?);

    let manifest = fs::read_to_string(path.join("Cargo.toml"))?;
    assert!(manifest.contains("name = \"daily-notes\""));
    assert!(manifest.contains("name = \"daily_notes_app\""));
    assert!(manifest.contains("rust-version = \"1.100.0\""));
    assert!(manifest.contains("license = \"MIT OR Apache-2.0\""));
    assert!(!manifest.contains("{{"));
    let toolchain = fs::read_to_string(path.join("rust-toolchain.toml"))?;
    assert!(toolchain.contains("channel = \"1.100.1\""));
    let attributes = fs::read_to_string(path.join(".gitattributes"))?;
    assert!(attributes.lines().any(|line| line == "*.sql text eol=lf"));
    for (name, expected) in [
        ("LICENSE-APACHE", include_str!("../../../LICENSE-APACHE")),
        ("LICENSE-MIT", include_str!("../../../LICENSE-MIT")),
    ] {
        assert_eq!(fs::read_to_string(path.join(name))?, expected);
    }
    assert!(fs::read_to_string(path.join("src/main.rs"))?.contains("daily_notes_app"));
    assert!(path.join("build.rs").is_file());
    assert!(path.join("tests/api.rs").is_file());
    assert!(path.join("migrations/1_create_notes.up.sql").is_file());
    assert!(path.join("migrations/1_create_notes.down.sql").is_file());
    Ok(())
}

#[test]
fn explicit_dependency_paths_keep_spaces_unicode_and_literal_template_markers() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let framework = directory.path().join("local checkout 📦 {{crate_name}}");
    for package in ["ruxt", "ruxt-db"] {
        let path = framework.join("crates").join(package);
        fs::create_dir_all(&path)?;
        fs::write(
            path.join("Cargo.toml"),
            format!("[package]\nname = {package:?}\n"),
        )?;
    }
    let path = directory.path().join("project location");
    assert_success(
        &cli()
            .arg("new")
            .arg(&path)
            .arg("--name")
            .arg("my-journal")
            .arg("--framework-path")
            .arg(&framework)
            .output()?,
    );

    let manifest = fs::read_to_string(path.join("Cargo.toml"))?;
    assert!(manifest.contains("name = \"my-journal\""));
    for package in ["ruxt", "ruxt-db"] {
        let dependency = dunce::canonicalize(framework.join("crates").join(package))?;
        let expected = serde_json::to_string(dependency.to_str().unwrap())?;
        assert!(manifest.contains(&format!("path = {expected}")));
    }
    Ok(())
}

#[test]
fn new_preserves_an_existing_directory_and_rejects_an_invalid_name() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let existing = directory.path().join("daily-notes");
    fs::create_dir(&existing)?;
    fs::write(existing.join("Cargo.toml"), "keep this file")?;

    assert!(!cli().arg("new").arg(&existing).output()?.status.success());
    assert_eq!(
        fs::read_to_string(existing.join("Cargo.toml"))?,
        "keep this file"
    );
    let invalid = directory.path().join("another-app");
    let output = cli()
        .arg("new")
        .arg(&invalid)
        .args(["--name", "9invalid"])
        .output()?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid Cargo package name"));
    assert!(!invalid.exists());
    Ok(())
}

#[test]
fn concurrent_migrations_get_distinct_versions_and_complete_pairs() -> Result<()> {
    const LATEST: i64 = 8_000_000_000_000_000_000;
    let project = tempfile::tempdir()?;
    fs::write(
        project.path().join("Cargo.toml"),
        "[package]\nname = \"example\"\n",
    )?;
    let migrations = project.path().join("migrations");
    fs::create_dir(&migrations)?;
    let existing = migrations.join(format!("{LATEST}_existing.up.sql"));
    fs::write(&existing, "existing migration")?;

    let workers = (0..4)
        .map(|_| {
            cli()
                .args(["make", "migration", "add_notes", "--project"])
                .arg(project.path())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
        })
        .collect::<std::io::Result<Vec<_>>>()?;
    for worker in workers {
        assert_success(&worker.wait_with_output()?);
    }

    for version in (LATEST + 1)..=(LATEST + 4) {
        assert!(
            migrations
                .join(format!("{version}_add_notes.up.sql"))
                .is_file()
        );
        assert!(
            migrations
                .join(format!("{version}_add_notes.down.sql"))
                .is_file()
        );
    }
    assert_eq!(fs::read_to_string(existing)?, "existing migration");
    Ok(())
}

#[test]
fn invalid_migration_name_does_not_create_files() -> Result<()> {
    let project = tempfile::tempdir()?;
    fs::write(
        project.path().join("Cargo.toml"),
        "[package]\nname = \"example\"\n",
    )?;
    let output = cli()
        .current_dir(project.path())
        .args(["make", "migration", "../escape"])
        .output()?;
    assert!(!output.status.success());
    assert!(!project.path().join("migrations").exists());
    Ok(())
}

#[test]
fn migration_versions_ignore_directories_named_like_sql_files() -> Result<()> {
    const EXISTING_VERSION: i64 = 8_000_000_000_000_000_000;
    let project = tempfile::tempdir()?;
    fs::write(
        project.path().join("Cargo.toml"),
        "[package]\nname = \"example\"\n",
    )?;
    let migrations = project.path().join("migrations");
    fs::create_dir(&migrations)?;
    let archive = migrations.join(format!("{}_archive.sql", i64::MAX));
    fs::create_dir(&archive)?;
    let existing = migrations.join(format!("{EXISTING_VERSION}_existing.up.sql"));
    fs::write(&existing, "SELECT 1;\n")?;

    assert_success(
        &cli()
            .current_dir(project.path())
            .args(["make", "migration", "add_labels"])
            .output()?,
    );

    let next = EXISTING_VERSION + 1;
    assert!(
        migrations
            .join(format!("{next}_add_labels.up.sql"))
            .is_file()
    );
    assert!(
        migrations
            .join(format!("{next}_add_labels.down.sql"))
            .is_file()
    );
    assert!(archive.is_dir());
    assert_eq!(fs::read_to_string(existing)?, "SELECT 1;\n");
    Ok(())
}
