use std::fs;
use std::path::Path;

use anyhow::Result;
use crossbeam_channel::{Receiver, unbounded};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};

use super::{OpenRequest, WINDOW_NAME, WindowState, is_request};
use crate::atomic_file;
use crate::program_folder::ProgramFolder;

/// Where this window receives what others want it to open.
pub struct WindowInbox {
    folder: Option<ProgramFolder>,
    /// Takes requests on a thread of its own, because a system dialog can stop the window for long.
    _watcher: RecommendedWatcher,
    requests: Receiver<OpenRequest>,
}

impl WindowInbox {
    pub fn open(parent: &Path, wake: impl Fn() + Send + 'static) -> Result<Self> {
        for abandoned in ProgramFolder::left_behind_in(parent) {
            delete(abandoned);
        }
        let folder = ProgramFolder::create(parent)?;
        let (sender, requests) = unbounded();
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let paths = event.into_iter().flat_map(|event| event.paths);
            for request in paths.filter(|path| is_request(path)).filter_map(|path| take(&path)) {
                if sender.send(request).is_ok() {
                    wake();
                }
            }
        })?;
        watcher.watch(folder.path(), RecursiveMode::NonRecursive)?;
        let inbox = Self { folder: Some(folder), _watcher: watcher, requests };
        inbox.show_folder(None)?;
        Ok(inbox)
    }

    /// Tells others which folder this window shows from now on.
    pub fn show_folder(&self, shown: Option<&Path>) -> Result<()> {
        if let Some(folder) = &self.folder {
            let state = WindowState { folder: shown.map(Path::to_path_buf) };
            atomic_file::replace(&folder.path().join(WINDOW_NAME), &serde_json::to_vec(&state)?)?;
        }
        Ok(())
    }

    pub fn has_requests(&self) -> bool {
        !self.requests.is_empty()
    }

    pub fn poll(&self) -> Vec<OpenRequest> {
        self.requests.try_iter().collect()
    }
}

impl Drop for WindowInbox {
    fn drop(&mut self) {
        if let Some(folder) = self.folder.take() {
            delete(folder);
        }
    }
}

/// Only whoever deletes the file may act on it, because its sender gives up at some point.
fn take(path: &Path) -> Option<OpenRequest> {
    let content = fs::read(path).ok()?;
    fs::remove_file(path).ok()?;
    serde_json::from_slice(&content).ok()
}

fn delete(folder: ProgramFolder) {
    for file in fs::read_dir(folder.path()).into_iter().flatten().flatten().map(|file| file.path()) {
        if is_request(&file) || file.file_name().is_some_and(|name| name == WINDOW_NAME) {
            let _ = fs::remove_file(file);
        }
    }
    folder.delete_if_empty();
}
