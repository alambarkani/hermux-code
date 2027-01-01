use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use crossbeam_channel::{Receiver, bounded};
use ignore::WalkBuilder;

use super::hidden_files::HiddenFiles;
use super::relative_label;

const MAX_FILES: usize = 200_000;

pub struct IndexedFile {
    pub path: PathBuf,
    /// Relative path with forward slashes, used for matching and display.
    pub label: String,
}

/// All files of the workspace for quick open, gathered in the background.
#[derive(Default)]
pub struct FileIndex {
    files: Arc<Vec<IndexedFile>>,
    pending: Option<Receiver<Vec<IndexedFile>>>,
}

impl FileIndex {
    pub fn refresh(&mut self, root: &Path, hidden: HiddenFiles, wake: impl Fn() + Send + 'static) {
        let (sender, receiver) = bounded(1);
        let root = root.to_path_buf();
        self.pending = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(collect_files(&root, &hidden));
            wake();
        });
    }

    pub fn poll(&mut self) {
        if let Some(files) = self.pending.as_ref().and_then(|pending| pending.try_recv().ok()) {
            self.files = Arc::new(files);
            self.pending = None;
        }
    }

    pub fn files(&self) -> &Arc<Vec<IndexedFile>> {
        &self.files
    }
}

/// Walks a folder like Git does: hidden files are included, ignored ones are not.
pub fn workspace_walker(root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != ".git");
    builder
}

fn collect_files(root: &Path, hidden: &HiddenFiles) -> Vec<IndexedFile> {
    let mut files: Vec<IndexedFile> = workspace_walker(root)
        .build()
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .map(|entry| IndexedFile {
            label: relative_label(Some(root), entry.path()),
            path: entry.into_path(),
        })
        .filter(|file| !hidden.hides(&file.label, false))
        .take(MAX_FILES)
        .collect();
    files.sort_by(|first, second| first.label.cmp(&second.label));
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn ignored_files_are_left_out() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("target")).unwrap();
        for (name, text) in [(".gitignore", "target\n"), ("a.rs", ""), ("target/b.rs", "")] {
            fs::write(folder.path().join(name), text).unwrap();
        }
        let labels: Vec<_> = collect_files(folder.path(), &HiddenFiles::default())
            .into_iter()
            .map(|file| file.label)
            .collect();
        assert_eq!(labels, [".gitignore", "a.rs"]);
    }
}
