use std::fs::{self, File};
use std::io::{self, Write};
use std::mem::DropGuard;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Rolls back only the files and directories this invocation created.
#[derive(Default)]
pub(crate) struct NewFiles {
    files: Vec<PathBuf>,
    directories: Vec<PathBuf>,
}

impl NewFiles {
    pub(crate) fn begin() -> DropGuard<Self, impl FnOnce(Self)> {
        DropGuard::new(Self::default(), Self::rollback)
    }

    pub(crate) fn create_dir(&mut self, path: PathBuf) -> Result<()> {
        fs::create_dir(&path)
            .with_context(|| format!("could not create new directory {}", path.display()))?;
        self.directories.push(path);
        Ok(())
    }

    pub(crate) fn write(&mut self, path: PathBuf, contents: &str) -> Result<()> {
        let mut file = File::create_new(&path)
            .with_context(|| format!("could not create new file {}", path.display()))?;
        self.files.push(path.clone());
        file.write_all(contents.as_bytes())
            .with_context(|| format!("could not write {}", path.display()))
    }

    fn rollback(self) {
        for path in self.files.into_iter().rev() {
            report_cleanup_error(&path, fs::remove_file(&path));
        }
        for path in self.directories.into_iter().rev() {
            report_cleanup_error(&path, fs::remove_dir(&path));
        }
    }
}

fn report_cleanup_error(path: &Path, result: io::Result<()>) {
    if let Err(error) = result
        && error.kind() != io::ErrorKind::NotFound
    {
        eprintln!("warning: could not clean up {}: {error}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_file_creation_rolls_back_only_files_it_created() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let first = directory.path().join("first.sql");
        let existing = directory.path().join("existing.sql");
        fs::write(&existing, "existing content")?;

        {
            let mut files = NewFiles::begin();
            files.write(first.clone(), "new content")?;
            assert!(files.write(existing.clone(), "replacement").is_err());
        }

        assert!(!first.exists());
        assert_eq!(fs::read_to_string(existing)?, "existing content");
        Ok(())
    }
}
