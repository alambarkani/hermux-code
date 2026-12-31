use std::io;
use std::path::Path;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use crossbeam_channel::{Receiver, Sender, bounded, unbounded};

use super::backup::Backup;
use super::backup_folder::BackupFolder;
use crate::editor::buffer::BufferId;

enum Task {
    Write(BufferId, Backup),
    Remove(BufferId),
    /// Deletes folders whose content was written again, unless anything of it could not be.
    DeleteReplaced(Vec<BackupFolder>),
    /// Reports that all earlier tasks are done.
    Report(Sender<()>),
}

/// Writes backups on a thread of its own, so that large files never slow down typing.
pub struct BackupWriter {
    folder: Arc<BackupFolder>,
    /// Only empty while this is dropped, which tells the thread to finish.
    tasks: Option<Sender<Task>>,
    errors: Receiver<io::Error>,
    thread: Option<JoinHandle<()>>,
}

impl BackupWriter {
    pub fn start(parent: &Path) -> io::Result<Self> {
        let folder = Arc::new(BackupFolder::create(parent)?);
        let (tasks, waiting) = unbounded();
        let (failed, errors) = unbounded();
        let thread = thread::Builder::new().name("backups".to_owned()).spawn({
            let folder = Arc::clone(&folder);
            move || carry_out(&folder, &waiting, &failed)
        })?;
        Ok(Self { folder, tasks: Some(tasks), errors, thread: Some(thread) })
    }

    pub fn write(&self, id: BufferId, backup: Backup) {
        self.send(Task::Write(id, backup));
    }

    pub fn remove(&self, id: BufferId) {
        self.send(Task::Remove(id));
    }

    pub fn delete_replaced(&self, folders: Vec<BackupFolder>) {
        self.send(Task::DeleteReplaced(folders));
    }

    pub fn wait_until_done(&self) {
        let (done, is_done) = bounded(1);
        self.send(Task::Report(done));
        // Also returns if the thread has ended.
        let _ = is_done.recv();
    }

    pub fn take_error(&self) -> Option<io::Error> {
        self.errors.try_iter().last()
    }

    pub fn delete_all(mut self) {
        self.finish();
        let folder = Arc::clone(&self.folder);
        drop(self);
        if let Some(folder) = Arc::into_inner(folder) {
            folder.delete();
        }
    }

    fn send(&self, task: Task) {
        if let Some(tasks) = &self.tasks {
            let _ = tasks.send(task);
        }
    }

    fn finish(&mut self) {
        self.tasks = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for BackupWriter {
    fn drop(&mut self) {
        self.finish();
    }
}

fn carry_out(folder: &BackupFolder, waiting: &Receiver<Task>, failed: &Sender<io::Error>) {
    let mut has_failed = false;
    for task in waiting {
        let result = match task {
            Task::Write(id, backup) => folder.write(id, &backup),
            Task::Remove(id) => folder.remove(id),
            Task::DeleteReplaced(folders) => {
                if !has_failed {
                    folders.into_iter().for_each(BackupFolder::delete);
                }
                Ok(())
            }
            Task::Report(done) => {
                let _ = done.send(());
                Ok(())
            }
        };
        if let Err(error) = result {
            has_failed = true;
            let _ = failed.send(error);
        }
    }
}
