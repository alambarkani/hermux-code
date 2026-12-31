use super::HermuxApp;
use crate::editor::buffer::BufferId;

/// The state of the open files that a question to a language server was about.
pub(super) struct OpenFilesSnapshot {
    revisions: Vec<(BufferId, u64)>,
}

impl HermuxApp {
    pub(super) fn open_files_snapshot(&self) -> OpenFilesSnapshot {
        let revisions = self.buffers.iter().map(|buffer| (buffer.id, buffer.document.revision())).collect();
        OpenFilesSnapshot { revisions }
    }

    /// Files that were closed since do not count.
    pub(super) fn have_open_files_changed_since(&self, snapshot: &OpenFilesSnapshot) -> bool {
        snapshot.revisions.iter().any(|(id, revision)| {
            self.buffers.get(*id).is_some_and(|buffer| buffer.document.revision() != *revision)
        })
    }
}
