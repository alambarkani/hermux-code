use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use super::backup::Backup;
use crate::atomic_file;
use crate::editor::buffer::BufferId;

const LOCK_NAME: &str = "lock";
const BACKUP_EXTENSION: &str = "json";

/// The backups of one running program. The lock ends with the program, however that happens,
/// so a folder that can be locked was left behind by a crash.
pub struct BackupFolder {
    path: PathBuf,
    lock: File,
}

impl BackupFolder {
    pub fn create(parent: &Path) -> io::Result<Self> {
        let started = jiff::Timestamp::now().as_nanosecond();
        let path = parent.join(format!("{}-{started}", std::process::id()));
        fs::create_dir_all(&path)?;
        let lock = File::create_new(path.join(LOCK_NAME))?;
        lock.try_lock()?;
        Ok(Self { path, lock })
    }

    pub fn left_behind_in(parent: &Path) -> Vec<Self> {
        let folders = fs::read_dir(parent).into_iter().flatten().flatten();
        let mut found: Vec<Self> = folders.filter_map(|folder| Self::take_over(folder.path())).collect();
        found.sort_by(|a, b| a.path.cmp(&b.path));
        found
    }

    fn take_over(path: PathBuf) -> Option<Self> {
        let lock = File::options().write(true).open(path.join(LOCK_NAME)).ok()?;
        lock.try_lock().ok()?;
        Some(Self { path, lock })
    }

    pub fn write(&self, id: BufferId, backup: &Backup) -> io::Result<()> {
        atomic_file::replace(&self.backup_path(id), &serde_json::to_vec(backup)?)
    }

    pub fn remove(&self, id: BufferId) -> io::Result<()> {
        fs::remove_file(self.backup_path(id))
    }

    /// Files that cannot be read are renamed and stay, so that they can be repaired by hand.
    pub fn read_all(&self) -> (Vec<Backup>, Vec<PathBuf>) {
        let mut paths = self.backup_paths();
        paths.sort_by_key(|path| path.file_stem().and_then(|id| id.to_str()?.parse::<BufferId>().ok()));
        let (mut backups, mut unreadable) = (Vec::new(), Vec::new());
        for path in paths {
            let content = fs::read(&path).ok();
            match content.and_then(|content| serde_json::from_slice(&content).ok()) {
                Some(backup) => backups.push(backup),
                None => {
                    let kept = path.with_extension("unreadable");
                    unreadable.push(if fs::rename(&path, &kept).is_ok() { kept } else { path });
                }
            }
        }
        (backups, unreadable)
    }

    pub fn delete(self) {
        for path in self.backup_paths() {
            let _ = fs::remove_file(path);
        }
        drop(self.lock);
        let _ = fs::remove_file(self.path.join(LOCK_NAME));
        // Fails when an unreadable backup is still in there, which is intended.
        let _ = fs::remove_dir(&self.path);
    }

    fn backup_path(&self, id: BufferId) -> PathBuf {
        self.path.join(id.to_string()).with_extension(BACKUP_EXTENSION)
    }

    fn backup_paths(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(&self.path).into_iter().flatten().flatten();
        files
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == BACKUP_EXTENSION))
            .collect()
    }
}
