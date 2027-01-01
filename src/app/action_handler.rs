use std::sync::Arc;

use eframe::egui::ViewportCommand;

use super::HermuxApp;
use super::action::{Action, AfterQuitting};
use super::encoding_handler::SaveTrigger;
use super::shortcut_recording::ShortcutRecording;
use crate::editor::editing::Indentation;
use crate::editor::highlighter::find_syntax;
use crate::editor::text_file::{LineEnding, modified_time};
use crate::git::{ChangeKind, FileChange, GitOperation};
use crate::settings::Settings;
use crate::ui::activity_bar::SideView;
use crate::ui::dialog::{Dialog, DialogChoice};
use crate::workspace::file_operations;

impl HermuxApp {
    pub(super) fn perform(&mut self, action: Action) {
        match action {
            Action::Run(command) => self.run(command),
            Action::OpenFile { path, location, is_preview } => self.open_file(&path, location.as_ref(), is_preview),
            Action::OpenFolder(path) => self.open_folder(&path),
            Action::SetFolderTrust { path, is_trusted } => self.set_folder_trust(&path, is_trusted),
            Action::OpenDiff(path) => self.open_diff(&path),
            Action::GoTo(location) => self.go_to(&location),
            Action::ActivateTab { group, tab } => self.groups.activate(group, tab),
            Action::PinTab { group, tab } => {
                if let Some(tab) = self.groups.iter_mut().nth(group).and_then(|group| group.tabs.get_mut(tab)) {
                    tab.is_preview = false;
                }
            }
            Action::CloseTab { group, tab } => self.close_tabs(group, vec![tab]),
            Action::CloseOtherTabs { group, tab } => {
                let count = self.groups.iter().nth(group).map_or(0, |group| group.tabs.len());
                self.close_tabs(group, (0..count).filter(|other| *other != tab).collect());
            }
            Action::DockTab { from, target } => self.groups.dock_tab(from, target),
            Action::DockPanel { panel, edge } => self.panel_placement.dock(panel, edge),
            Action::FocusGroup(group) => self.groups.focus(group),
            Action::DiscardBuffers(ids) => self.discard_buffers(&ids),
            Action::SaveAndClose(ids) => {
                for id in ids {
                    if self.save_buffer(id) {
                        self.discard_buffers(&[id]);
                    }
                }
            }
            Action::ReloadBuffer(id) => self.reload_buffer(id),
            Action::OverwriteFile(id) => {
                self.write_buffer(id, SaveTrigger::User);
            }
            Action::CreateFile { parent, name } => self.create_item(&parent, &name, false),
            Action::CreateFolder { parent, name } => self.create_item(&parent, &name, true),
            Action::Rename { path, name } => self.rename_item(&path, &name),
            Action::AskToDelete(path) => self.ask_to_delete(path),
            Action::Delete(path) => self.delete_item(&path),
            Action::RevealInFileManager(path) => {
                if let Err(error) = file_operations::reveal_in_file_manager(&path) {
                    self.notifications.error(format!("{error:#}."));
                }
            }
            Action::RevealInExplorer(path) => {
                self.side_view = SideView::Explorer;
                self.is_sidebar_visible = true;
                self.explorer.select(&path);
                if let Some(folder) = &mut self.folder {
                    folder.tree.reveal(&path);
                }
            }
            Action::CopyText(text) => self.context.copy_text(text),
            Action::OpenTerminalIn(folder) => self.open_terminal(Some(&folder)),
            Action::Git(operation) => self.run_git(operation),
            Action::AskToDiscard(changes) => self.ask_to_discard(changes),
            Action::DiscardChanges(changes) => self.discard_changes(&changes),
            Action::FindInFolder(folder) => self.find_in_folder(&folder),
            Action::AskToReplaceInFiles => self.ask_to_replace_in_files(),
            Action::ReplaceInFiles => self.replace_in_files(),
            Action::ChangeSettings(settings) => self.change_settings(*settings),
            Action::RecordShortcut { command, replaced } => {
                self.shortcut_recording = Some(ShortcutRecording::new(command, replaced));
            }
            Action::ChangeShortcuts { command, shortcuts } => self.change_shortcuts(command, &shortcuts),
            Action::SetTheme(theme) => self.change_settings(Settings {
                theme,
                ..self.settings.clone()
            }),
            Action::SetLanguage(name) => {
                let theme = Arc::clone(&self.theme.code);
                if let Some(buffer) = self.active_buffer_id().and_then(|id| self.buffers.get_mut(id)) {
                    buffer.set_syntax(find_syntax(name), theme);
                }
            }
            Action::ToggleLineEnding => {
                if let Some(buffer) = self.active_buffer_id().and_then(|id| self.buffers.get_mut(id)) {
                    let ending = match buffer.document.format.line_ending {
                        LineEnding::Lf => LineEnding::CrLf,
                        LineEnding::CrLf => LineEnding::Lf,
                    };
                    buffer.document.set_line_ending(ending);
                }
            }
            Action::ChooseEncodingForReading(path) => self.choose_encoding_for_reading(&path),
            Action::ChooseEncodingForSaving(id) => self.choose_encoding_for_saving(id),
            Action::OpenWithEncoding { path, encoding } => self.open_with_encoding(&path, encoding),
            Action::ReopenWithEncoding { id, encoding } => self.reopen_with_encoding(id, encoding),
            Action::SaveWithEncoding { id, encoding, has_bom } => self.save_with_encoding(id, encoding, has_bom),
            Action::SaveDespiteLosses(id) => self.save_despite_losses(id),
            Action::ChangeCode(action) => self.run_code_action(action),
            Action::CloseReferences => self.close_references(),
            Action::SetIndentation { uses_spaces, width } => {
                if let Some(buffer) = self.active_buffer_id().and_then(|id| self.buffers.get_mut(id)) {
                    buffer.indentation = Indentation { uses_spaces, width };
                }
            }
            Action::OpenExtension { id, section } => self.open_extension(&id, section),
            Action::AskToInstallExtension(id) => self.ask_to_install_extension(&id),
            Action::InstallExtension(id) => self.install_extension(&id),
            Action::UninstallExtension(id) => self.uninstall_extension(&id),
            Action::ChangeExtensionSetting { id, key, value } => self.change_extension_setting(&id, &key, value),
            Action::ResetExtensionSettings(id) => self.reset_extension_settings(&id),
            Action::InstallUpdate => self.updater.install(),
            Action::OpenDownloadPage => self.open_download_page(),
            Action::OpenReleaseNotes => self.open_release_notes(),
            Action::Restart => self.restart(),
            Action::SaveAllAndQuit(next) => {
                if self.save_all() {
                    self.quit(next);
                }
            }
            Action::Quit(next) => self.quit(next),
        }
    }

    pub(super) fn quit(&mut self, next: AfterQuitting) {
        self.after_quitting = next;
        self.may_close = true;
        self.context.send_viewport_cmd(ViewportCommand::Close);
    }

    pub(super) fn change_settings(&mut self, settings: Settings) {
        if let Err(error) = self.config.save_settings(&settings) {
            self.notifications.error(format!("Settings could not be saved: {error}"));
        }
        self.settings_modified = modified_time(&self.config.settings_path());
        self.apply_settings(settings);
    }

    pub(super) fn run_git(&mut self, operation: GitOperation) {
        let Some(folder) = &mut self.folder else {
            self.notifications.info("Open a folder to use Git.");
            return;
        };
        if !folder.is_trusted() {
            self.manage_folder_trust();
            return;
        }
        if matches!(operation, GitOperation::Commit { .. }) {
            self.source_control.message.clear();
        }
        folder.repository.run(operation);
    }

    fn ask_to_discard(&mut self, changes: Vec<FileChange>) {
        let title = match changes.as_slice() {
            [change] => format!("Discard the changes in {}?", change.path),
            many => format!("Discard the changes in {} files?", many.len()),
        };
        self.dialog = Some(Dialog {
            title,
            detail: "Edited files go back to their staged or committed version, which cannot be undone. \
                     New files are moved to the Recycle Bin."
                .to_owned(),
            choices: vec![
                DialogChoice::new("Discard Changes", Action::DiscardChanges(changes)),
                DialogChoice::cancel(),
            ],
        });
    }

    fn discard_changes(&mut self, changes: &[FileChange]) {
        let (new_files, tracked): (Vec<&FileChange>, Vec<&FileChange>) =
            changes.iter().partition(|change| change.kind == ChangeKind::Untracked);
        for change in new_files {
            let path = self.resolve(change.path.as_ref());
            self.delete_item(&path);
        }
        let paths: Vec<String> = tracked.into_iter().map(|change| change.path.clone()).collect();
        if !paths.is_empty() {
            self.run_git(GitOperation::Discard(paths));
        } else if let Some(folder) = &self.folder {
            folder.repository.refresh();
        }
    }
}
