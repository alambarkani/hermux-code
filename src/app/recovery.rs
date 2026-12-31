use super::HermuxApp;
use crate::editor::buffer::{Buffer, BufferId};
use crate::editor::document::{Document, Edit, EditKind};
use crate::editor::selection::Selection;
use crate::editor::text_decoding::Decoding;
use crate::editor::text_file::{self, LoadedText};
use crate::recovery::Backup;

impl HermuxApp {
    /// Brings back edits that were not saved when the program crashed.
    pub(super) fn restore_unsaved_work(&mut self) {
        let leftovers = self.unsaved_work.find_leftovers();
        let mut titles = Vec::new();
        for backup in leftovers.backups {
            let id = self.restore_backup(backup);
            if let Some(released) = self.groups.show_buffer(id, false) {
                self.release_buffer(released);
            }
            titles.extend(self.buffers.get(id).map(|buffer| buffer.document.title()));
        }
        if !titles.is_empty() {
            self.groups.focus_editor();
            self.notifications.info(format!(
                "HermuxCode did not close properly last time. Your unsaved changes are back: {}.",
                titles.join(", ")
            ));
        }
        for path in leftovers.unreadable {
            self.notifications
                .error(format!("Unsaved changes could not be restored. They are kept in {}.", path.display()));
        }
        let replaced = self.unsaved_work.replace_leftovers(documents(self.buffers.iter()));
        self.report_backup_problem(replaced.err());
    }

    pub(super) fn back_up_unsaved_work(&mut self) {
        match self.unsaved_work.update(documents(self.buffers.iter())) {
            Ok(Some(wait)) => self.context.request_repaint_after(wait),
            Ok(None) => {}
            Err(error) => self.report_backup_problem(Some(error)),
        }
        let error = self.unsaved_work.take_error();
        self.report_backup_problem(error);
    }

    /// Unsaved work is only dropped after the user has agreed, not when Windows ends the program.
    pub(super) fn finish_backups(&mut self) {
        if self.may_close || self.buffers.unsaved().is_empty() {
            self.unsaved_work.discard();
        } else {
            // The window is already gone, so there is nowhere to report a failure.
            let _ = self.unsaved_work.write_changes(documents(self.buffers.iter()));
            self.unsaved_work.wait_until_written();
        }
    }

    fn report_backup_problem(&mut self, error: Option<String>) {
        if let Some(error) = error {
            self.notifications
                .error(format!("Unsaved changes cannot be backed up, so save often: {error}"));
        }
    }

    fn restore_backup(&mut self, backup: Backup) -> BufferId {
        let (theme, settings) = (&self.theme.code, &self.settings);
        let open = |path| self.buffers.open(path, backup.chosen_encoding, theme, settings);
        let opened = backup.path.as_deref().map(open);
        let id = match (opened, &backup.path) {
            (Some(Err(_)), Some(path)) => return self.restore_lost_file(path.clone(), backup),
            (Some(Ok(id)), _) if self.buffers.get(id).is_some_and(|buffer| !buffer.document.is_dirty()) => id,
            // Also when two programs had unsaved changes in the same file, to keep both.
            _ => self.buffers.open_untitled(theme, settings),
        };
        let is_read_differently = |buffer: &Buffer| {
            let document = &buffer.document;
            document.path().is_some() && document.chosen_encoding() != backup.chosen_encoding
        };
        if let Some(encoding) = backup.chosen_encoding
            && self.buffers.get(id).is_some_and(is_read_differently)
        {
            self.read_again(id, Decoding::Chosen(encoding));
        }
        if let Some(buffer) = self.buffers.get_mut(id) {
            apply_backup(buffer, backup);
        }
        id
    }

    /// For files that were deleted or cannot be opened any more.
    fn restore_lost_file(&mut self, path: std::path::PathBuf, backup: Backup) -> BufferId {
        let loaded = LoadedText {
            text: backup.text.to_string(),
            format: backup.format,
            modified: backup.modified_on_disk,
            chosen_encoding: backup.chosen_encoding,
            is_lossy: false,
        };
        let mut document = Document::from_loaded(path, loaded);
        document.mark_unsaved();
        self.buffers.add_file(document, &self.theme.code, &self.settings)
    }
}

/// Replaces the text as an edit, so that undoing it shows what was saved.
fn apply_backup(buffer: &mut Buffer, backup: Backup) {
    let document = &mut buffer.document;
    let cursor = Selection::caret(backup.cursor.min(backup.text.len_chars()));
    if *document.rope() == backup.text {
        document.set_selection(cursor);
    } else {
        let edit = Edit::new(0..document.rope().len_chars(), backup.text.to_string());
        document.apply(vec![edit], EditKind::Other, Some(vec![cursor]));
    }
    if document.format != backup.format {
        document.format = backup.format;
        document.mark_unsaved();
    }
    if let (Some(path), true) = (document.path(), document.is_dirty()) {
        let modified = text_file::modified_time(path);
        buffer.has_disk_conflict = modified.is_some() && modified != backup.modified_on_disk;
        document.modified_on_disk = backup.modified_on_disk;
    }
}

fn documents<'a>(buffers: impl Iterator<Item = &'a Buffer>) -> impl Iterator<Item = (BufferId, &'a Document)> {
    buffers.map(|buffer| (buffer.id, &buffer.document))
}
