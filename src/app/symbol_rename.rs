use std::path::PathBuf;
use std::sync::Arc;

use super::HermuxApp;
use crate::editor::buffer::BufferId;
use crate::editor::movement::is_word_char;
use crate::language::LanguageServer;
use crate::language::rename::{FileEdits, OpenDocument, PendingRename, RenameRequest, TextPosition};
use crate::ui::rename_box::{RenameBox, RenameBoxResult};

/// A rename from asking for the new name until the language server has answered.
pub(super) struct SymbolRename {
    rename_box: RenameBox,
    server: Arc<dyn LanguageServer>,
    path: PathBuf,
    position: TextPosition,
    request: Option<SentRequest>,
}

struct SentRequest {
    answer: PendingRename,
    new_name: String,
    /// The state of the open files that the answer refers to.
    revisions: Vec<(BufferId, u64)>,
}

impl HermuxApp {
    /// Renaming needs to understand the code, which only language servers do.
    pub(super) fn start_symbol_rename(&mut self) {
        let Some(buffer) = self.active_buffer_id().and_then(|id| self.buffers.get(id)) else {
            return;
        };
        let language = buffer.highlighter.syntax_name();
        let Some(server) = self.language_servers.for_language(language) else {
            self.notifications
                .info(format!("Renaming needs a language server for {language}, and none is installed."));
            return;
        };
        let Some(path) = buffer.document.path() else {
            self.notifications.info("Save the file before renaming something in it.");
            return;
        };
        let cursor = buffer.document.primary().head;
        let name = buffer.document.slice(buffer.document.word_at(cursor).range());
        if name.is_empty() || !name.chars().all(is_word_char) {
            self.notifications.info("Put the cursor on a name to rename it.");
            return;
        }
        let (line, column) = buffer.document.line_and_column(cursor);
        self.symbol_rename = Some(SymbolRename {
            rename_box: RenameBox::new(name),
            server,
            path: path.to_path_buf(),
            position: TextPosition { line, column },
            request: None,
        });
    }

    pub(super) fn show_rename_box(&mut self) {
        let Some(rename) = &mut self.symbol_rename else {
            return;
        };
        match rename.rename_box.show(&self.context, &self.theme) {
            RenameBoxResult::Open => {}
            RenameBoxResult::Dismissed => {
                self.symbol_rename = None;
                self.groups.focus_editor();
            }
            RenameBoxResult::Submitted(new_name) => self.request_rename(new_name),
        }
    }

    fn request_rename(&mut self, new_name: String) {
        let Some(rename) = &mut self.symbol_rename else {
            return;
        };
        let open_documents = self
            .buffers
            .iter()
            .filter_map(|buffer| {
                Some(OpenDocument {
                    path: buffer.document.path()?.to_path_buf(),
                    text: buffer.document.rope().clone(),
                })
            })
            .collect();
        let context = self.context.clone();
        let (reply, answer) = PendingRename::new(move || context.request_repaint());
        rename.request = Some(SentRequest {
            answer,
            new_name: new_name.clone(),
            revisions: self
                .buffers
                .iter()
                .map(|buffer| (buffer.id, buffer.document.revision()))
                .collect(),
        });
        let request = RenameRequest {
            path: rename.path.clone(),
            position: rename.position,
            new_name,
            open_documents,
        };
        rename.server.rename(request, reply);
    }

    pub(super) fn poll_symbol_rename(&mut self) {
        let Some(rename) = &mut self.symbol_rename else {
            return;
        };
        let Some(answer) = rename.request.as_ref().and_then(|request| request.answer.poll()) else {
            return;
        };
        let Some(request) = rename.request.take() else {
            return;
        };
        match answer.and_then(|files| self.finish_rename(&files, &request)) {
            Ok(()) => {
                self.symbol_rename = None;
                self.groups.focus_editor();
            }
            Err(error) => {
                if let Some(rename) = &mut self.symbol_rename {
                    rename.rename_box.show_error(error);
                }
            }
        }
    }

    fn finish_rename(&mut self, files: &[FileEdits], request: &SentRequest) -> Result<(), String> {
        let has_changed = request.revisions.iter().any(|(id, revision)| {
            self.buffers
                .get(*id)
                .is_some_and(|buffer| buffer.document.revision() != *revision)
        });
        if has_changed {
            return Err("An open file has changed in the meantime. Try again.".to_owned());
        }
        let summary = self.apply_workspace_edit(files)?;
        self.notifications.info(format!(
            "Renamed to {}. Places: {}, files: {}.",
            request.new_name, summary.place_count, summary.file_count
        ));
        Ok(())
    }
}
