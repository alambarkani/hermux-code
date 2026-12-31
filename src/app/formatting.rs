//! Gives files the usual layout of their language, which language servers know.

use std::time::{Duration, Instant};

use super::HermuxApp;
use super::workspace_edit::document_edits;
use crate::editor::buffer::BufferId;
use crate::language::formatting::FormattingRequest;
use crate::language::reply::Pending;
use crate::language::text::TextEdit;

/// Saving matters more than the layout, so it does not wait for long.
const MAX_SAVE_DELAY: Duration = Duration::from_secs(2);

/// A file whose layout a language server is working on.
pub(super) struct FormattingSession {
    buffer: BufferId,
    revision: u64,
    pending: Pending<Vec<TextEdit>>,
    purpose: Purpose,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    /// The user has asked for it and wants to know if it does not work.
    Format,
    Save { deadline: Instant },
}

impl HermuxApp {
    pub(super) fn format_active_file(&mut self) {
        let Some(id) = self.active_assisted_buffer() else {
            return;
        };
        self.request_formatting(id, Purpose::Format);
    }

    /// Saves for the user, after formatting the file if that is wanted.
    pub(super) fn format_and_save(&mut self, id: BufferId) {
        let is_formatted = self.settings.format_on_save
            && self.buffers.get(id).is_some_and(|buffer| {
                buffer.document.path().is_some() && self.language_server_for(buffer).is_some()
            });
        if is_formatted {
            self.request_formatting(id, Purpose::Save { deadline: Instant::now() + MAX_SAVE_DELAY });
        } else {
            self.save_buffer(id);
        }
    }

    pub(super) fn format_and_save_all(&mut self) {
        for id in self.buffers.unsaved() {
            self.format_and_save(id);
        }
    }

    /// Saves files that still wait for their layout as they are, before something could close them.
    pub(super) fn finish_waiting_saves(&mut self) {
        let (saves, others) = std::mem::take(&mut self.formatting)
            .into_iter()
            .partition::<Vec<_>, _>(|session| session.purpose != Purpose::Format);
        self.formatting = others;
        for session in saves {
            self.save_buffer(session.buffer);
        }
    }

    fn request_formatting(&mut self, id: BufferId, purpose: Purpose) {
        // A second key press must not put off a save that is already on its way.
        if self.formatting.iter().any(|session| session.buffer == id && session.purpose != Purpose::Format) {
            return;
        }
        self.sync_documents();
        let Some(buffer) = self.buffers.get(id) else {
            return;
        };
        let (Some(server), Some(path)) = (self.language_server_for(buffer), buffer.document.path()) else {
            return;
        };
        let request = FormattingRequest {
            path: path.to_path_buf(),
            tab_size: buffer.indentation.width,
            uses_spaces: buffer.indentation.uses_spaces,
            waits_for_server: purpose == Purpose::Format,
        };
        let revision = buffer.document.revision();
        let (reply, pending) = self.new_request();
        server.format(request, reply);
        self.formatting.retain(|session| session.buffer != id);
        self.formatting.push(FormattingSession { buffer: id, revision, pending, purpose });
    }

    pub(super) fn poll_formatting(&mut self) {
        for session in std::mem::take(&mut self.formatting) {
            if let Some(answer) = session.pending.poll() {
                self.finish_formatting(&session, answer);
                continue;
            }
            if let Purpose::Save { deadline } = session.purpose {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    self.save_unformatted(session.buffer);
                    continue;
                }
                self.context.request_repaint_after(remaining);
            }
            self.formatting.push(session);
        }
    }

    fn finish_formatting(&mut self, session: &FormattingSession, answer: Result<Vec<TextEdit>, String>) {
        let result = answer.and_then(|edits| self.apply_formatting(session, &edits));
        if session.purpose != Purpose::Format {
            // Code with a mistake can often not be formatted, which is no reason to complain at every save.
            self.save_buffer(session.buffer);
            return;
        }
        match result {
            Ok(true) => {}
            Ok(false) => self.notifications.info("The file is already formatted."),
            Err(error) => self.notifications.info(error),
        }
    }

    fn save_unformatted(&mut self, id: BufferId) {
        if self.save_buffer(id) {
            self.notifications.info("Saved without formatting, because the language server took too long.");
        }
    }

    /// Returns whether something has changed.
    fn apply_formatting(&mut self, session: &FormattingSession, edits: &[TextEdit]) -> Result<bool, String> {
        let buffer = self.buffers.get_mut(session.buffer).ok_or("The file has been closed.")?;
        if buffer.document.revision() != session.revision {
            return Err("The file has changed in the meantime. Try again.".to_owned());
        }
        let edits = document_edits(&buffer.document, edits).ok_or("The changes do not fit the text of the file.")?;
        buffer.document.break_undo_group();
        buffer.document.apply_keeping_selections(edits);
        Ok(buffer.document.revision() != session.revision)
    }
}
