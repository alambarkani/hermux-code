use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::backup::Backup;
use crate::atomic_file;
use crate::editor::buffer::BufferId;
use crate::program_folder::ProgramFolder;

const BACKUP_EXTENSION: &str = "json";

/// The backups of one running program.
pub struct BackupFolder {
    folder: ProgramFolder,
}

impl BackupFolder {
    pub fn create(parent: &Path) -> io::Result<Self> {
        Ok(Self { folder: ProgramFolder::create(parent)? })
    }

    pub fn left_behind_in(parent: &Path) -> Vec<Self> {
        ProgramFolder::left_behind_in(parent).into_iter().map(|folder| Self { folder }).collect()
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
        // Stays if an unreadable backup is still in there.
        self.folder.delete_if_empty();
    }

    fn backup_path(&self, id: BufferId) -> PathBuf {
        self.folder.path().join(id.to_string()).with_extension(BACKUP_EXTENSION)
    }

    fn backup_paths(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(self.folder.path()).into_iter().flatten().flatten();
        files
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == BACKUP_EXTENSION))
            .collect()
    }
}
