use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::HermuxApp;
use crate::editor::buffer::BufferId;
use crate::language::OpenDocument;

/// Servers would have to analyse every key press otherwise.
const SETTLE_TIME: Duration = Duration::from_millis(150);

/// Tells whether the language servers know the current state of the open files.
#[derive(Default)]
pub(super) struct DocumentSync {
    sent: Vec<DocumentState>,
    latest: Vec<DocumentState>,
    changed_at: Option<Instant>,
}

#[derive(Clone, PartialEq)]
struct DocumentState {
    id: BufferId,
    revision: u64,
    path: PathBuf,
    language: String,
}

impl DocumentSync {
    /// Makes new servers receive everything.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// How long to wait until the state should be sent, or `None` if the servers know it.
    fn remaining_wait(&mut self, current: Vec<DocumentState>) -> Option<Duration> {
        if current == self.sent {
            self.latest = current;
            return None;
        }
        if current != self.latest || self.changed_at.is_none() {
            self.latest = current;
            self.changed_at = Some(Instant::now());
        }
        Some(SETTLE_TIME.saturating_sub(self.changed_at?.elapsed()))
    }
}

impl HermuxApp {
    /// Sends changes to the language servers once typing pauses.
    pub(super) fn sync_settled_documents(&mut self) {
        let current = self.document_states();
        match self.document_sync.remaining_wait(current) {
            Some(Duration::ZERO) => self.sync_documents(),
            Some(wait) => self.context.request_repaint_after(wait),
            None => {}
        }
    }

    /// Sends changes right away, so that a request refers to the current text.
    pub(super) fn sync_documents(&mut self) {
        let current = self.document_states();
        if current == self.document_sync.sent {
            return;
        }
        let documents: Vec<OpenDocument> = self
            .buffers
            .iter()
            .filter(|buffer| self.language_server_for(buffer).is_some())
            .filter_map(|buffer| {
                Some(OpenDocument {
                    path: buffer.document.path()?.to_path_buf(),
                    language: buffer.highlighter.syntax_name().to_owned(),
                    text: buffer.document.rope().clone(),
                })
            })
            .collect();
        self.language_servers.update_documents(&documents);
        self.document_sync.sent = current;
        self.document_sync.changed_at = None;
    }

    pub(super) fn tell_servers_about_saving(&mut self, id: BufferId) {
        self.sync_documents();
        if let Some(buffer) = self.buffers.get(id)
            && let Some(path) = buffer.document.path()
            && let Some(server) = self.language_server_for(buffer)
        {
            server.file_saved(path);
        }
    }

    /// Only files in languages that have a server.
    fn document_states(&self) -> Vec<DocumentState> {
        self.buffers
            .iter()
            .filter(|buffer| self.language_server_for(buffer).is_some())
            .filter_map(|buffer| {
                Some(DocumentState {
                    id: buffer.id,
                    revision: buffer.document.revision(),
                    path: buffer.document.path()?.to_path_buf(),
                    language: buffer.highlighter.syntax_name().to_owned(),
                })
            })
            .collect()
    }
}
