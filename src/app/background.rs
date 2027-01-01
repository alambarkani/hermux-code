use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::ViewportCommand;

use super::HermuxApp;
use super::action::{Action, AfterQuitting};
use super::editor_groups::TabContent;
use super::encoding_handler::SaveTrigger;
use super::navigation::Place;
use crate::editor::document::Document;
use crate::editor::text_decoding::Decoding;
use crate::editor::text_encoding::TextEncoding;
use crate::editor::text_file;
use crate::git::OriginalText;
use crate::settings::{OpenFile, Session};
use crate::ui::dialog::{Dialog, DialogChoice};
use crate::ui::diff_view::Version;

const AUTO_SAVE_DELAY: Duration = Duration::from_secs(1);
const SESSION_SAVE_INTERVAL: Duration = Duration::from_secs(20);

impl HermuxApp {
    /// Takes in results from other threads and does small periodic jobs.
    pub(super) fn poll_background_work(&mut self) {
        let mut changed_paths = None;
        if let Some(folder) = &mut self.folder {
            folder.index.poll();
            for error in folder.repository.poll() {
                self.notifications.error(error);
            }
            if let Some(watcher) = &mut folder.watcher {
                changed_paths = watcher.poll();
                if watcher.is_settling() {
                    self.context.request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        if let Some(paths) = changed_paths {
            self.handle_changed_files(&paths);
        }
        if self.terminals.poll(&self.context) {
            self.is_panel_visible = false;
            self.groups.focus_editor();
        }
        self.poll_open_requests();
        self.sync_settled_documents();
        self.poll_language_reports();
        self.poll_symbol_rename();
        self.poll_formatting();
        self.poll_updates();
        self.poll_marketplace();
        self.update_background_programs();
        self.update_change_markers();
        self.update_diffs();
        self.pin_edited_previews();
        self.auto_save();
        self.back_up_unsaved_work();
        if self.session_saved_at.elapsed() > SESSION_SAVE_INTERVAL {
            self.save_session();
        }
    }

    fn handle_changed_files(&mut self, paths: &HashSet<PathBuf>) {
        if let Some(folder) = &mut self.folder {
            folder.tree.refresh();
            folder.repository.refresh();
        }
        self.check_open_files();
        self.language_servers.files_changed(paths.iter().map(PathBuf::as_path));
        let settings_path = self.config.settings_path();
        if paths.contains(&settings_path) {
            self.reload_settings();
        }
        if paths.contains(&self.config.shortcuts_path()) {
            self.reload_shortcuts();
        }
    }

    /// Reloads files that other programs changed, unless that would lose edits.
    pub(super) fn check_open_files(&mut self) {
        for buffer in self.buffers.iter_mut() {
            let Some(path) = buffer.document.path().map(PathBuf::from) else {
                continue;
            };
            let modified = text_file::modified_time(&path);
            if modified.is_none() || modified == buffer.document.modified_on_disk {
                continue;
            }
            if buffer.document.is_dirty() {
                buffer.has_disk_conflict = true;
            } else if let Ok(loaded) = text_file::load(&path, buffer.document.decoding(self.settings.fallback_encoding)) {
                buffer.document.reload(loaded);
            }
        }
    }

    fn update_change_markers(&mut self) {
        let Some(folder) = &mut self.folder else {
            return;
        };
        let revision = folder.repository.originals_revision();
        let fallback = self.settings.fallback_encoding;
        for buffer in self.buffers.iter_mut() {
            let original = match buffer.document.path() {
                Some(path) => folder.repository.original_text(path, buffer.document.encoding_on_disk(), fallback),
                None => None,
            };
            match original {
                Some(OriginalText::Loading) => {}
                Some(OriginalText::Loaded(text)) => buffer.update_markers(Some(text), revision),
                _ => buffer.update_markers(None, revision),
            }
        }
    }

    fn update_diffs(&mut self) {
        let Some(folder) = &mut self.folder else {
            return;
        };
        let fallback = self.settings.fallback_encoding;
        for tab in self.groups.iter_mut().filter_map(|group| group.active_tab_mut()) {
            let TabContent::Diff(diff) = &mut tab.content else {
                continue;
            };
            let open_document = self
                .buffers
                .find(diff.path())
                .and_then(|id| self.buffers.get(id))
                .map(|buffer| &buffer.document);
            // Files that are not open are read again below, where their encoding is detected as well.
            let encoding = open_document.map_or(TextEncoding::Utf8, Document::encoding_on_disk);
            let original = match folder.repository.original_text(diff.path(), encoding, fallback) {
                Some(OriginalText::Loading) => continue,
                Some(OriginalText::Loaded(text)) => text.as_str(),
                _ => "",
            };
            // Reading from disk every frame would be wasteful, so the time stamp decides.
            let version = match open_document {
                Some(document) => Version::Edited(document.revision()),
                None => Version::OnDisk(text_file::modified_time(diff.path())),
            };
            if diff.is_current(original, version) {
                continue;
            }
            let current = match open_document {
                Some(document) => document.text(),
                None => text_file::load(diff.path(), Decoding::Detected { fallback })
                    .map(|loaded| loaded.text)
                    .unwrap_or_default(),
            };
            diff.update(original, &current, version, &self.theme.code);
        }
    }

    fn pin_edited_previews(&mut self) {
        for id in self.buffers.unsaved() {
            self.groups.pin_buffer(id);
        }
    }

    fn auto_save(&mut self) {
        if !self.settings.auto_save {
            return;
        }
        let waiting: Vec<_> = self
            .buffers
            .iter()
            .filter(|buffer| {
                let document = &buffer.document;
                // Without the user, nothing may get lost.
                let can_save = document.path().is_some() && !buffer.has_disk_conflict && !document.is_lossy();
                // A failed save is only tried again once there is something new to save.
                can_save && document.is_dirty() && buffer.unsavable_revision != Some(document.revision())
            })
            .map(|buffer| (buffer.id, buffer.time_since_edit()))
            .collect();
        for (id, idle) in waiting {
            if idle >= AUTO_SAVE_DELAY {
                self.save_buffer_for(id, SaveTrigger::AutoSave);
            } else {
                self.context.request_repaint_after(AUTO_SAVE_DELAY - idle);
            }
        }
    }

    pub(super) fn save_session(&mut self) {
        self.session_saved_at = std::time::Instant::now();
        let mut open_files: Vec<OpenFile> = Vec::new();
        for tab in self.groups.iter().flat_map(|group| &group.tabs) {
            let buffer = tab.buffer_id().and_then(|id| self.buffers.get(id));
            let Some((buffer, path)) = buffer.and_then(|buffer| Some((buffer, buffer.document.path()?))) else {
                continue;
            };
            if open_files.iter().all(|file| file.path != path) {
                open_files.push(OpenFile {
                    path: path.to_path_buf(),
                    line: buffer.document.line_of(buffer.document.primary().head),
                    encoding: buffer.document.chosen_encoding(),
                });
            }
        }
        let active_file = self
            .active_buffer_id()
            .and_then(|id| self.buffers.get(id))
            .and_then(|buffer| buffer.document.path())
            .map(PathBuf::from);
        let session = Session {
            folder: self.root().map(PathBuf::from),
            recent_folders: self.session.recent_folders.clone(),
            open_files,
            active_file,
            is_sidebar_hidden: !self.is_sidebar_visible,
            is_panel_visible: self.is_panel_visible,
            panel_placement: self.panel_placement,
        };
        if session != self.saved_session {
            if let Err(error) = self.config.save_session(&session) {
                self.notifications.error(format!("The session could not be saved: {error}"));
            }
            self.saved_session = session.clone();
            self.session = session;
        }
    }

    pub(super) fn reload_settings(&mut self) {
        let path = self.config.settings_path();
        let modified = text_file::modified_time(&path);
        if modified == self.settings_modified {
            return;
        }
        self.settings_modified = modified;
        let (settings, error) = self.config.load_settings();
        match error {
            Some(error) => self.notifications.error(error),
            None => self.apply_settings(settings),
        }
    }

    pub(super) fn apply_settings(&mut self, settings: crate::settings::Settings) {
        let theme_changed = settings.theme != self.settings.theme;
        let fallback_changed = settings.fallback_encoding != self.settings.fallback_encoding;
        self.settings = settings;
        self.update_hidden_files();
        if fallback_changed {
            // They read files on their own.
            self.start_language_servers();
        }
        if theme_changed {
            self.theme = crate::theme::ColorTheme::load(self.settings.theme);
            crate::ui::style::apply(&self.context, &self.theme);
            for buffer in self.buffers.iter_mut() {
                buffer.highlighter.set_theme(Arc::clone(&self.theme.code));
            }
            for tab in self.groups.iter_mut().flat_map(|group| &mut group.tabs) {
                if let TabContent::Diff(diff) = &mut tab.content {
                    diff.set_theme(&self.theme.code);
                }
            }
        }
    }

    /// Remembers the cursor for going back and forward.
    pub(super) fn record_place(&mut self) {
        let Some(buffer) = self.active_buffer_id().and_then(|id| self.buffers.get(id)) else {
            return;
        };
        if let Some(path) = buffer.document.path() {
            let (line, column) = buffer.document.line_and_column(buffer.document.primary().head);
            self.history.visit(Place {
                path: path.to_path_buf(),
                line,
                column,
            });
        }
    }

    /// Asks about unsaved changes before the window closes.
    pub(super) fn handle_close_request(&mut self) {
        if !self.context.input(|input| input.viewport().close_requested()) || self.may_close {
            return;
        }
        self.finish_waiting_saves();
        if !self.buffers.unsaved().is_empty() {
            self.context.send_viewport_cmd(ViewportCommand::CancelClose);
            self.ask_to_save_before_quitting(AfterQuitting::StayClosed);
        }
    }

    pub(super) fn ask_to_save_before_quitting(&mut self, next: AfterQuitting) {
        let names: Vec<String> = self
            .buffers
            .unsaved()
            .iter()
            .filter_map(|id| Some(self.buffers.get(*id)?.document.title()))
            .collect();
        self.dialog = Some(Dialog {
            title: "Save your changes before closing?".to_owned(),
            detail: format!("Unsaved changes will be lost: {}", names.join(", ")),
            choices: vec![
                DialogChoice::new("Save All", Action::SaveAllAndQuit(next)),
                DialogChoice::cancel(),
                DialogChoice::new("Don't Save", Action::Quit(next)),
            ],
        });
    }

    pub(super) fn handle_dropped_files(&mut self) {
        let dropped: Vec<PathBuf> = self.context.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.open_paths(dropped);
        }
    }
}
