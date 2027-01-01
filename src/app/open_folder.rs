use std::path::{Path, PathBuf};

use eframe::egui::Context;

use crate::git::GitRepository;
use crate::workspace::file_index::FileIndex;
use crate::workspace::file_tree::FileTree;
use crate::workspace::hidden_files::HiddenFiles;
use crate::workspace::watcher::WorkspaceWatcher;

/// The folder shown in the explorer with everything that keeps track of its files.
pub struct OpenFolder {
    pub root: PathBuf,
    pub tree: FileTree,
    pub index: FileIndex,
    hidden: HiddenFiles,
    pub repository: GitRepository,
    /// Missing when the system could not start watching, for example on some network drives.
    pub watcher: Option<WorkspaceWatcher>,
}

impl OpenFolder {
    pub fn new(root: &Path, is_trusted: bool, hidden: HiddenFiles, context: &Context) -> Self {
        let mut folder = Self {
            root: root.to_path_buf(),
            tree: FileTree::new(root.to_path_buf()),
            index: FileIndex::default(),
            hidden: hidden.clone(),
            repository: repository(root, is_trusted, context),
            watcher: WorkspaceWatcher::new(root, wake(context)).ok(),
        };
        folder.tree.hide(hidden);
        folder.refresh_index(context);
        folder
    }

    /// Only trusted folders may run programs that come with them.
    pub fn is_trusted(&self) -> bool {
        !self.repository.is_held_back()
    }

    pub fn set_trusted(&mut self, is_trusted: bool, context: &Context) {
        if is_trusted != self.is_trusted() {
            self.repository = repository(&self.root, is_trusted, context);
        }
    }

    pub fn hide(&mut self, hidden: HiddenFiles, context: &Context) {
        if hidden.patterns() != self.hidden.patterns() {
            self.tree.hide(hidden.clone());
            self.hidden = hidden;
            self.refresh_index(context);
        }
    }

    pub fn refresh_index(&mut self, context: &Context) {
        self.index.refresh(&self.root, self.hidden.clone(), wake(context));
    }
}

fn repository(root: &Path, is_trusted: bool, context: &Context) -> GitRepository {
    if is_trusted { GitRepository::open(root, wake(context)) } else { GitRepository::held_back() }
}

fn wake(context: &Context) -> impl Fn() + Send + 'static {
    let context = context.clone();
    move || context.request_repaint()
}
