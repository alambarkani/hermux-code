//! Folders that belong to one running program each.

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

const LOCK_NAME: &str = "lock";

/// The lock ends with the program, however that happens. A folder that can be locked was therefore
/// left behind by a crash, and one that cannot belongs to a program that is still running.
pub struct ProgramFolder {
    path: PathBuf,
    lock: File,
}

impl ProgramFolder {
    pub fn create(parent: &Path) -> io::Result<Self> {
        let started = jiff::Timestamp::now().as_nanosecond();
        let path = parent.join(format!("{}-{started}", std::process::id()));
        fs::create_dir_all(&path)?;
        let lock = File::create_new(path.join(LOCK_NAME))?;
        lock.try_lock()?;
        Ok(Self { path, lock })
    }

    pub fn left_behind_in(parent: &Path) -> Vec<Self> {
        let mut found: Vec<Self> = subfolders(parent).into_iter().filter_map(Self::take_over).collect();
        found.sort_by(|a, b| a.path.cmp(&b.path));
        found
    }

    /// The folders of running programs, this one included.
    pub fn in_use_in(parent: &Path) -> Vec<PathBuf> {
        subfolders(parent).into_iter().filter(|folder| is_in_use(folder)).collect()
    }

    fn take_over(path: PathBuf) -> Option<Self> {
        let lock = File::options().write(true).open(path.join(LOCK_NAME)).ok()?;
        lock.try_lock().ok()?;
        Some(Self { path, lock })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Keeps the folder if something else than the lock is still in there.
    pub fn delete_if_empty(self) {
        drop(self.lock);
        let _ = fs::remove_file(self.path.join(LOCK_NAME));
        let _ = fs::remove_dir(&self.path);
    }
}

fn subfolders(parent: &Path) -> Vec<PathBuf> {
    fs::read_dir(parent).into_iter().flatten().flatten().map(|folder| folder.path()).collect()
}

fn is_in_use(folder: &Path) -> bool {
    File::options()
        .write(true)
        .open(folder.join(LOCK_NAME))
        .is_ok_and(|lock| matches!(lock.try_lock(), Err(TryLockError::WouldBlock)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_in_use_until_their_program_ends() {
        let parent = tempfile::tempdir().unwrap();
        let folder = ProgramFolder::create(parent.path()).unwrap();
        let path = folder.path().to_path_buf();
        assert_eq!(ProgramFolder::in_use_in(parent.path()), [path.clone()]);
        assert!(ProgramFolder::left_behind_in(parent.path()).is_empty());
        drop(folder);
        assert!(ProgramFolder::in_use_in(parent.path()).is_empty());
        for folder in ProgramFolder::left_behind_in(parent.path()) {
            folder.delete_if_empty();
        }
        assert!(!path.exists());
    }
}
