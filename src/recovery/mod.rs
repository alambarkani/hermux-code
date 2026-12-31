//! Keeps copies of unsaved edits on disk, so that they survive a crash.

mod backup;
mod backup_folder;
mod backup_writer;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub use backup::Backup;
use backup_folder::BackupFolder;
use backup_writer::BackupWriter;

use crate::editor::buffer::BufferId;
use crate::editor::document::Document;
use crate::editor::text_file::FileFormat;

const INTERVAL: Duration = Duration::from_secs(2);

/// What a crash left behind.
#[derive(Default)]
pub struct Leftovers {
    pub backups: Vec<Backup>,
    pub unreadable: Vec<PathBuf>,
}

#[derive(PartialEq)]
struct Version {
    revision: u64,
    format: FileFormat,
    path: Option<PathBuf>,
}

impl Version {
    fn of(document: &Document) -> Self {
        Self {
            revision: document.revision(),
            format: document.format,
            path: document.path().map(PathBuf::from),
        }
    }
}

pub struct UnsavedWork {
    parent: PathBuf,
    /// Started with the first unsaved edit.
    writer: Option<BackupWriter>,
    written: HashMap<BufferId, Version>,
    last_update: Option<Instant>,
    leftover_folders: Vec<BackupFolder>,
    has_reported_error: bool,
}

impl UnsavedWork {
    pub fn new(parent: PathBuf) -> Self {
        Self {
            parent,
            writer: None,
            written: HashMap::new(),
            last_update: None,
            leftover_folders: Vec::new(),
            has_reported_error: false,
        }
    }

    /// Reads what crashed programs left behind, but not what other running ones are working on.
    /// It stays on disk until [`Self::replace_leftovers`].
    pub fn find_leftovers(&mut self) -> Leftovers {
        self.leftover_folders = BackupFolder::left_behind_in(&self.parent);
        let mut leftovers = Leftovers::default();
        for folder in &self.leftover_folders {
            let (backups, unreadable) = folder.read_all();
            leftovers.backups.extend(backups);
            leftovers.unreadable.extend(unreadable);
        }
        leftovers
    }

    /// Backs up the restored documents under the care of this program, then drops the old backups.
    pub fn replace_leftovers<'a>(
        &mut self,
        documents: impl Iterator<Item = (BufferId, &'a Document)>,
    ) -> Result<(), String> {
        if self.leftover_folders.is_empty() {
            return Ok(());
        }
        self.write_changes(documents)?;
        let folders = std::mem::take(&mut self.leftover_folders);
        self.writer()?.delete_replaced(folders);
        Ok(())
    }

    /// Backs up changed documents every few seconds. Returns when to call this again, if that is needed.
    pub fn update<'a>(
        &mut self,
        documents: impl Iterator<Item = (BufferId, &'a Document)>,
    ) -> Result<Option<Duration>, String> {
        let elapsed = self.last_update.map_or(INTERVAL, |last| last.elapsed());
        if elapsed >= INTERVAL {
            self.last_update = Some(Instant::now());
            return self.write_changes(documents).map(|()| None);
        }
        let mut dirty = documents.filter(|(_, document)| document.is_dirty());
        let is_waiting = dirty.any(|(id, document)| self.written.get(&id) != Some(&Version::of(document)));
        Ok(is_waiting.then(|| INTERVAL - elapsed))
    }

    pub fn write_changes<'a>(
        &mut self,
        documents: impl Iterator<Item = (BufferId, &'a Document)>,
    ) -> Result<(), String> {
        let mut outdated = std::mem::take(&mut self.written);
        for (id, document) in documents.filter(|(_, document)| document.is_dirty()) {
            let version = Version::of(document);
            if outdated.remove(&id).as_ref() != Some(&version) {
                self.writer()?.write(id, Backup::of(document));
            }
            self.written.insert(id, version);
        }
        if let Some(writer) = &self.writer {
            outdated.keys().for_each(|id| writer.remove(*id));
        }
        Ok(())
    }

    /// For when the program ends but unsaved work has to stay.
    pub fn wait_until_written(&self) {
        if let Some(writer) = &self.writer {
            writer.wait_until_done();
        }
    }

    /// An error of the writing thread, only once because it would come back with every edit.
    pub fn take_error(&mut self) -> Option<String> {
        let error = self.writer.as_ref()?.take_error()?;
        (!std::mem::replace(&mut self.has_reported_error, true)).then(|| error.to_string())
    }

    /// For when the program ends and nothing unsaved is worth keeping.
    pub fn discard(&mut self) {
        self.written.clear();
        if let Some(writer) = self.writer.take() {
            writer.delete_all();
        }
    }

    fn writer(&mut self) -> Result<&BackupWriter, String> {
        if self.writer.is_none() {
            self.writer = Some(BackupWriter::start(&self.parent).map_err(|error| error.to_string())?);
        }
        self.writer.as_ref().ok_or_else(|| "The backups were not started.".to_owned())
    }
}

#[cfg(test)]
mod tests;
