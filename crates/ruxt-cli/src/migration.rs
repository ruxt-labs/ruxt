use std::fs::{self, OpenOptions};
use std::mem::DropGuard;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};

use crate::files::NewFiles;

pub(crate) fn create(project: &Path, name: &str) -> Result<[PathBuf; 2]> {
    validate_name(name)?;
    ensure!(
        project.join("Cargo.toml").is_file(),
        "no Cargo.toml found in {}; pass the project directory with --project",
        project.display()
    );

    let directory = project.join("migrations");
    fs::create_dir_all(&directory)
        .with_context(|| format!("could not create {}", directory.display()))?;

    // Keep the lock file in place so every invocation locks the same file.
    let lock_path = directory.join(".ruxt.lock");
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .with_context(|| format!("could not open migration lock {}", lock_path.display()))?;
    lock.lock()
        .with_context(|| format!("could not lock {}", lock_path.display()))?;

    let version = next_version(&directory)?;
    let up = directory.join(format!("{version}_{name}.up.sql"));
    let down = directory.join(format!("{version}_{name}.down.sql"));

    let mut files = NewFiles::begin();
    files.write(up.clone(), "-- Add the SQL for this migration here.\n")?;
    files.write(
        down.clone(),
        "-- Add the SQL to reverse this migration here.\n",
    )?;
    DropGuard::dismiss(files);

    Ok([up, down])
}

fn validate_name(name: &str) -> Result<()> {
    let mut characters = name.bytes();
    ensure!(
        characters
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic())
            && characters.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')),
        "invalid migration name {name:?}; start with a letter and use only ASCII letters, digits, underscores, or hyphens"
    );
    Ok(())
}

fn next_version(directory: &Path) -> Result<i64> {
    let mut latest = 0;
    let entries = fs::read_dir(directory)
        .with_context(|| format!("could not read migrations in {}", directory.display()))?;
    for entry in entries {
        let entry =
            entry.with_context(|| format!("could not read an entry in {}", directory.display()))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some((version, description)) = name.split_once('_') else {
            continue;
        };
        if !description.ends_with(".sql") {
            continue;
        }
        let Ok(version) = version.parse::<i64>() else {
            continue;
        };

        // Match SQLx's discovery of regular files, including symlinks to files.
        let path = entry.path();
        if fs::metadata(&path)
            .with_context(|| format!("could not read metadata for {}", path.display()))?
            .is_file()
        {
            latest = latest.max(version);
        }
    }

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock is earlier than the Unix epoch")?
        .as_millis();
    let timestamp = i64::try_from(timestamp).context("migration timestamp is out of range")?;
    let next = latest
        .checked_add(1)
        .context("migration versions are exhausted")?;
    Ok(next.max(timestamp))
}
