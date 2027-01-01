use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::HermuxApp;
use super::action::{Action, Location};
use super::editor_groups::TabContent;
use super::encoding_handler::SaveTrigger;
use super::open_folder::OpenFolder;
use crate::editor::buffer::BufferId;
use crate::editor::document::{Document, Edit, EditKind};
use crate::editor::selection::Selection;
use crate::editor::text_decoding::Decoding;
use crate::editor::text_file;
use crate::ui::dialog::{Dialog, DialogChoice};
use crate::workspace::companion_files::{Companion, Move, rename_together};
use crate::workspace::{file_operations, is_same_path, relative_label};

impl HermuxApp {
    pub(super) fn open_folder(&mut self, path: &Path) {
        if !path.is_dir() {
            self.notifications
                .error(format!("{} is not a folder any more.", path.display()));
            self.session.recent_folders.retain(|recent| recent != path);
            return;
        }
        self.search.search.clear();
        self.groups.close_tabs_without_buffers();
        let trust = self.trust_decision(path);
        let hidden = self.hidden_files(path);
        self.search.hidden_patterns = hidden.patterns().to_owned();
        self.folder = Some(OpenFolder::new(path, trust == Some(true), hidden, &self.context));
        if trust.is_none() {
            self.ask_to_trust(path.to_path_buf());
        }
        self.start_language_servers();
        self.session.remember_folder(path);
        self.announce_folder();
        self.is_sidebar_visible = true;
    }

    pub(super) fn open_file(&mut self, path: &Path, location: Option<&Location>, is_preview: bool) {
        let path = self.resolve(path);
        let id = match self.buffers.open(&path, None, &self.theme.code, &self.settings) {
            Ok(id) => id,
            Err(error) => {
                self.report_failed_opening(&path, &error);
                return;
            }
        };
        if let Some(released) = self.groups.show_buffer(id, is_preview) {
            self.release_buffer(released);
        }
        self.explorer.select(&path);
        if let Some(folder) = &mut self.folder {
            folder.tree.reveal(&path);
        }
        if let Some(location) = location {
            self.go_to(location);
        }
    }

    /// Paths from Git are relative to the repository, which can start above the open folder.
    pub(super) fn resolve(&self, path: &Path) -> PathBuf {
        if path.is_absolute() {
            return path.to_path_buf();
        }
        self.folder
            .as_ref()
            .and_then(|folder| folder.repository.absolute_path(&path.to_string_lossy()))
            .unwrap_or_else(|| path.to_path_buf())
            // Joining Git's forward slashes leaves a mixed path, which would not match others.
            .components()
            .collect()
    }

    pub(super) fn go_to(&mut self, location: &Location) {
        let Some(buffer) = self.active_buffer_id().and_then(|id| self.buffers.get_mut(id)) else {
            return;
        };
        let document = &mut buffer.document;
        let line = location.line.min(document.line_count() - 1);
        let start = document.offset_at(line, location.columns.start);
        let end = document.offset_at(line, location.columns.end);
        document.set_selection(Selection::new(start, end));
        if let Some(tab) = self.groups.active_tab_mut() {
            tab.view.reveal_centered();
            tab.view.request_focus();
        }
    }

    pub(super) fn release_buffer(&mut self, id: BufferId) {
        if let Some(path) = self.buffers.remove(id).and_then(|buffer| buffer.document.path().map(PathBuf::from)) {
            self.closed_files.retain(|closed| *closed != path);
            self.closed_files.push(path);
        }
    }

    /// Closes tabs, asking first when that would lose changes.
    pub(super) fn close_tabs(&mut self, group: usize, tabs: Vec<usize>) {
        self.finish_waiting_saves();
        let mut unsaved = Vec::new();
        for tab in tabs.into_iter().rev() {
            let Some(content) = self.groups.iter().nth(group).and_then(|group| group.tabs.get(tab)) else {
                continue;
            };
            let id = content.buffer_id();
            let is_unsaved = id
                .and_then(|id| self.buffers.get(id))
                .is_some_and(|buffer| buffer.document.is_dirty());
            let is_shown_elsewhere = self
                .groups
                .iter()
                .flat_map(|group| &group.tabs)
                .filter(|other| id.is_some() && other.buffer_id() == id)
                .count()
                > 1;
            if let (Some(id), true, false) = (id, is_unsaved, is_shown_elsewhere) {
                unsaved.push(id);
            } else if let Some(released) = self.groups.close_tab(group, tab) {
                self.release_buffer(released);
            }
        }
        if !unsaved.is_empty() {
            self.ask_about_unsaved(unsaved);
        }
    }

    fn ask_about_unsaved(&mut self, ids: Vec<BufferId>) {
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| Some(self.buffers.get(*id)?.document.title()))
            .collect();
        self.dialog = Some(Dialog {
            title: format!("Do you want to save the changes to {}?", names.join(", ")),
            detail: "Your changes will be lost if you don't save them.".to_owned(),
            choices: vec![
                DialogChoice::new("Save", Action::SaveAndClose(ids.clone())),
                DialogChoice::cancel(),
                DialogChoice::new("Don't Save", Action::DiscardBuffers(ids)),
            ],
        });
    }

    pub(super) fn discard_buffers(&mut self, ids: &[BufferId]) {
        for id in ids {
            self.groups.close_buffer(*id);
            self.release_buffer(*id);
        }
    }

    /// Saves a buffer, asking for a name or about conflicts where needed.
    /// Returns whether the file was written.
    pub(super) fn save_buffer(&mut self, id: BufferId) -> bool {
        self.save_buffer_for(id, SaveTrigger::User)
    }

    pub(super) fn save_buffer_for(&mut self, id: BufferId, trigger: SaveTrigger) -> bool {
        let Some(buffer) = self.buffers.get_mut(id) else {
            return false;
        };
        let Some(path) = buffer.document.path() else {
            return self.save_buffer_as(id);
        };
        let on_disk = text_file::modified_time(path);
        if on_disk.is_some() && on_disk != buffer.document.modified_on_disk {
            buffer.has_disk_conflict = true;
            self.dialog = Some(Dialog {
                title: format!("{} has changed on disk", buffer.document.title()),
                detail: "Another program changed this file after you opened it. Overwriting replaces those changes \
                         with your version, reloading drops your unsaved edits."
                    .to_owned(),
                choices: vec![
                    DialogChoice::new("Overwrite", Action::OverwriteFile(id)),
                    DialogChoice::cancel(),
                    DialogChoice::new("Reload", Action::ReloadBuffer(id)),
                ],
            });
            return false;
        }
        self.write_buffer(id, trigger)
    }

    pub(super) fn save_buffer_as(&mut self, id: BufferId) -> bool {
        let Some(buffer) = self.buffers.get(id) else {
            return false;
        };
        let folder = buffer
            .document
            .path()
            .and_then(Path::parent)
            .or(self.root())
            .map(PathBuf::from);
        let mut dialog = rfd::FileDialog::new().set_file_name(buffer.document.title());
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.save_file() else {
            return false;
        };
        self.save_buffer_to(id, path)
    }

    pub(super) fn save_buffer_to(&mut self, id: BufferId, path: PathBuf) -> bool {
        // Another buffer for the replaced file would show text that no longer exists.
        if let Some(other) = self.buffers.find(&path).filter(|other| *other != id) {
            self.discard_buffers(&[other]);
        }
        let theme = Arc::clone(&self.theme.code);
        if let Some(buffer) = self.buffers.get_mut(id) {
            let document = &mut buffer.document;
            if !document.path().is_some_and(|earlier| is_same_path(earlier, &path)) {
                document.accept_losses();
            }
            document.mark_unsaved();
            document.modified_on_disk = text_file::modified_time(&path);
            document.set_path(path);
            buffer.redetect_syntax(theme);
        }
        self.write_buffer(id, SaveTrigger::User)
    }

    pub(super) fn write_buffer(&mut self, id: BufferId, trigger: SaveTrigger) -> bool {
        let trims = self.settings.trim_trailing_whitespace;
        let Some(buffer) = self.buffers.get_mut(id) else {
            return false;
        };
        if trims {
            trim_trailing_whitespace(&mut buffer.document);
        }
        let document = &mut buffer.document;
        let Some(path) = document.path().map(PathBuf::from) else {
            return false;
        };
        // Writing an untouched file could still change it, for example if its line endings are mixed.
        let on_disk = text_file::modified_time(&path);
        let is_untouched = !document.is_dirty() && on_disk.is_some() && on_disk == document.modified_on_disk;
        if document.is_lossy() && !is_untouched {
            if trigger == SaveTrigger::User {
                self.ask_to_save_despite_losses(id);
            }
            return false;
        }
        let saved = if is_untouched {
            Ok(on_disk)
        } else {
            text_file::save(&path, &document.text(), document.format)
        };
        match saved {
            Ok(modified) => {
                document.mark_saved(modified);
                buffer.has_disk_conflict = false;
                buffer.is_unencodable_reported = false;
            }
            Err(error) => {
                self.report_failed_save(id, &error, trigger);
                return false;
            }
        }
        self.tell_servers_about_saving(id);
        if let Some(folder) = &mut self.folder {
            folder.repository.refresh();
            folder.tree.refresh();
        }
        if path == self.config.settings_path() {
            self.reload_settings();
        }
        if path == self.config.shortcuts_path() {
            self.reload_shortcuts();
        }
        true
    }

    /// Returns whether everything could be saved.
    pub(super) fn save_all(&mut self) -> bool {
        let mut saved_all = true;
        for id in self.buffers.unsaved() {
            saved_all &= self.save_buffer(id);
        }
        saved_all
    }

    pub(super) fn reload_buffer(&mut self, id: BufferId) {
        let fallback = self.settings.fallback_encoding;
        if let Some(decoding) = self.buffers.get(id).map(|buffer| buffer.document.decoding(fallback)) {
            self.read_again(id, decoding);
        }
    }

    pub(super) fn create_item(&mut self, parent: &Path, name: &str, is_folder: bool) {
        let created = if is_folder {
            file_operations::create_folder(parent, name)
        } else {
            file_operations::create_file(parent, name)
        };
        match created {
            Ok(path) => {
                if let Some(folder) = &mut self.folder {
                    folder.tree.refresh();
                    folder.tree.reveal(&path);
                }
                self.explorer.select(&path);
                if !is_folder {
                    self.open_file(&path, None, false);
                }
            }
            Err(error) => self.notifications.error(format!("{error:#}.")),
        }
    }

    pub(super) fn rename_item(&mut self, path: &Path, name: &str) {
        let moves = match rename_together(path, name, &self.companions_of(path)) {
            Ok(moves) => moves,
            Err(error) => {
                self.notifications.error(format!("{error:#}."));
                return;
            }
        };
        for renamed in &moves {
            self.follow_renamed(renamed);
        }
        if let Some(folder) = &mut self.folder {
            folder.tree.refresh();
        }
        if let Some(item) = moves.last() {
            self.explorer.select(&item.to);
        }
    }

    /// Open files follow, also when a folder above them was renamed.
    fn follow_renamed(&mut self, renamed: &Move) {
        let theme = Arc::clone(&self.theme.code);
        for buffer in self.buffers.iter_mut() {
            let moved = buffer
                .document
                .path()
                .and_then(|open| open.strip_prefix(&renamed.from).ok())
                .map(|rest| if rest.as_os_str().is_empty() { renamed.to.clone() } else { renamed.to.join(rest) });
            if let Some(moved) = moved {
                buffer.document.set_path(moved);
                buffer.redetect_syntax(Arc::clone(&theme));
            }
        }
    }

    pub(super) fn ask_to_delete(&mut self, path: PathBuf) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let kind = if path.is_dir() { "the folder" } else { "the file" };
        let companions: Vec<String> = self.companions_of(&path).iter().map(Companion::name).collect();
        let together =
            if companions.is_empty() { String::new() } else { format!(" together with {}", companions.join(" and ")) };
        self.dialog = Some(Dialog {
            title: format!("Delete {kind} \"{name}\"?"),
            detail: format!("It is moved to the Recycle Bin{together}, so you can restore it."),
            choices: vec![
                DialogChoice::new("Move to Recycle Bin", Action::Delete(path)),
                DialogChoice::cancel(),
            ],
        });
    }

    /// Unsaved edits of deleted files stay open, so nothing is lost by accident.
    pub(super) fn delete_item(&mut self, path: &Path) {
        let companions = self.companions_of(path);
        if let Err(error) = file_operations::move_to_trash(path) {
            self.notifications.error(format!("{error:#}."));
            return;
        }
        self.close_deleted(path);
        for companion in companions {
            match file_operations::move_to_trash(&companion.path) {
                Ok(()) => self.close_deleted(&companion.path),
                Err(error) => self.notifications.error(format!("{} was left behind: {error:#}.", companion.name())),
            }
        }
        if let Some(folder) = &mut self.folder {
            folder.tree.refresh();
        }
    }

    fn close_deleted(&mut self, path: &Path) {
        let closed: Vec<BufferId> = self
            .buffers
            .iter()
            .filter(|buffer| {
                !buffer.document.is_dirty() && buffer.document.path().is_some_and(|open| open.starts_with(path))
            })
            .map(|buffer| buffer.id)
            .collect();
        for id in closed {
            self.groups.close_buffer(id);
            self.buffers.remove(id);
        }
    }

    pub(super) fn ask_to_replace_in_files(&mut self) {
        // The search may have been changed in the frame in which the button was clicked.
        if !self.search.can_replace() {
            return;
        }
        let files = match self.search.search.results.len() {
            1 => "1 file".to_owned(),
            count => format!("{count} files"),
        };
        let limit_note = if self.search.search.hit_limit {
            " The list of results was cut off, so more files can have matches."
        } else {
            ""
        };
        self.dialog = Some(Dialog {
            title: format!("Replace in {files}?"),
            detail: format!(
                "Every match of \"{}\" in the listed files is replaced with \"{}\". \
                 Files that are not open are saved right away.{limit_note}",
                self.search.query.pattern, self.search.replacement
            ),
            choices: vec![
                DialogChoice::new("Replace", Action::ReplaceInFiles),
                DialogChoice::cancel(),
            ],
        });
    }

    /// Open files are only edited, so that the change can be reviewed and undone there.
    pub(super) fn replace_in_files(&mut self) {
        if !self.search.can_replace() {
            self.notifications.info("The search has changed, so nothing was replaced.");
            return;
        }
        let paths: Vec<PathBuf> = self
            .search
            .search
            .results
            .iter()
            .map(|file| file.path.clone())
            .collect();
        let (query, replacement) = (self.search.query.clone(), self.search.replacement.clone());
        let decoding = Decoding::Detected { fallback: self.settings.fallback_encoding };
        let (mut replaced, mut changed_files) = (0, 0);
        let mut unchanged = Vec::new();
        for path in paths {
            if let Some(buffer) = self.buffers.find(&path).and_then(|id| self.buffers.get_mut(id)) {
                let document = &mut buffer.document;
                if let Some((text, count)) = query.replace_all_in(&document.text(), &replacement) {
                    let caret = Selection::caret(document.primary().head);
                    let edit = Edit::new(0..document.rope().len_chars(), text);
                    document.apply(vec![edit], EditKind::Other, Some(vec![caret]));
                    replaced += count;
                    changed_files += 1;
                }
                continue;
            }
            let label = relative_label(self.root(), &path);
            let loaded = match text_file::load(&path, decoding) {
                Ok(loaded) => loaded,
                Err(error) => {
                    unchanged.push(format!("{label}: {error}."));
                    continue;
                }
            };
            if let Some((text, count)) = query.replace_all_in(&loaded.text, &replacement) {
                match text_file::save(&path, &text, loaded.format) {
                    Ok(_) => {
                        replaced += count;
                        changed_files += 1;
                    }
                    Err(error) => unchanged.push(format!("{label}: {error}.")),
                }
            }
        }
        self.report_unchanged_files(&unchanged);
        self.notifications
            .info(format!("Replaced {replaced} matches in {changed_files} files."));
        self.search.restart();
        if let Some(folder) = &self.folder {
            folder.repository.refresh();
        }
    }

    fn report_unchanged_files(&mut self, reasons: &[String]) {
        const MAX_SHOWN: usize = 5;
        if reasons.is_empty() {
            return;
        }
        let mut lines = vec![format!("Files in which nothing was replaced: {}.", reasons.len())];
        lines.extend(reasons.iter().take(MAX_SHOWN).cloned());
        if reasons.len() > MAX_SHOWN {
            lines.push("…".to_owned());
        }
        self.notifications.error(lines.join("\n"));
    }

    /// Opens the active file next to its committed version.
    pub(super) fn open_diff(&mut self, path: &Path) {
        let path = self.resolve(path);
        let indentation = self.settings.indentation();
        let view = crate::ui::diff_view::DiffView::new(path, &self.theme.code, indentation);
        self.groups.show_diff(view);
    }

    pub(super) fn active_path(&self) -> Option<PathBuf> {
        let tab = self.groups.active_tab()?;
        match &tab.content {
            TabContent::Buffer(id) => self.buffers.get(*id)?.document.path().map(PathBuf::from),
            TabContent::Diff(diff) => Some(diff.path().to_path_buf()),
            TabContent::Settings | TabContent::Shortcuts(_) | TabContent::Extension(_) => None,
        }
    }
}

fn trim_trailing_whitespace(document: &mut Document) {
    let edits: Vec<Edit> = (0..document.line_count())
        .filter_map(|line| {
            let text = document.line_text(line);
            let kept = text.trim_end().chars().count();
            let length = text.chars().count();
            let start = document.line_start(line);
            (kept < length).then(|| Edit::new(start + kept..start + length, ""))
        })
        .collect();
    if edits.is_empty() {
        return;
    }
    let carets: Vec<Selection> = document
        .selections()
        .iter()
        .map(|selection| {
            let (line, column) = document.line_and_column(selection.head);
            let kept = document.line_text(line).trim_end().chars().count();
            let removed_before: usize = edits
                .iter()
                .filter(|edit| edit.range.end <= document.line_start(line))
                .map(|edit| edit.range.len())
                .sum();
            Selection::caret(document.line_start(line) + column.min(kept) - removed_before)
        })
        .collect();
    document.apply(edits, EditKind::Other, Some(carets));
}
