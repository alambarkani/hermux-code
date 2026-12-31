use std::path::{Path, PathBuf};

use super::HermuxApp;
use super::action::Action;
use crate::editor::buffer::BufferId;
use crate::editor::text_decoding::Decoding;
use crate::editor::text_encoding::TextEncoding;
use crate::editor::text_file::{self, LoadError, SaveError};
use crate::ui::dialog::{Dialog, DialogChoice};
use crate::ui::quick_input::{Choice, QuickInput};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SaveTrigger {
    User,
    /// Must neither ask nor repeat itself.
    AutoSave,
}

impl HermuxApp {
    pub(super) fn change_encoding(&mut self) {
        let Some(buffer) = self.active_buffer_id().and_then(|id| self.buffers.get(id)) else {
            return;
        };
        let id = buffer.id;
        let Some(path) = buffer.document.path().map(PathBuf::from) else {
            self.choose_encoding_for_saving(id);
            return;
        };
        let choice = |label: &str, detail: &str, action| Choice {
            label: label.to_owned(),
            detail: detail.to_owned(),
            action,
        };
        let choices = vec![
            choice("Reopen with Encoding", "if characters look wrong", Action::ChooseEncodingForReading(path)),
            choice("Save with Encoding", "converts the file", Action::ChooseEncodingForSaving(id)),
        ];
        let hint = format!("The encoding is {}. Select what to change", buffer.document.format.encoding_label());
        self.quick_input = Some(QuickInput::choices(&hint, choices));
    }

    pub(super) fn choose_encoding_for_reading(&mut self, path: &Path) {
        let open = self.buffers.find(path).and_then(|id| self.buffers.get(id));
        let current = open.map(|buffer| buffer.document.encoding_on_disk());
        let choices = TextEncoding::all()
            .map(|encoding| Choice {
                label: encoding.name().to_owned(),
                detail: detail(encoding, Some(encoding) == current),
                action: Action::OpenWithEncoding { path: path.to_path_buf(), encoding },
            })
            .collect();
        self.quick_input = Some(QuickInput::choices("Select the encoding that the file was written in", choices));
    }

    pub(super) fn choose_encoding_for_saving(&mut self, id: BufferId) {
        let Some(current) = self.buffers.get(id).map(|buffer| buffer.document.format) else {
            return;
        };
        let mut formats = vec![current];
        for encoding in TextEncoding::all() {
            // Without a mark, UTF-16 may not be recognized when the file is opened again.
            let marks: &[bool] = match encoding {
                TextEncoding::Utf8 => &[false, true],
                TextEncoding::Utf16Le | TextEncoding::Utf16Be => &[true],
                TextEncoding::CodePage(_) => &[false],
            };
            formats.extend(marks.iter().map(|has_bom| text_file::FileFormat { encoding, has_bom: *has_bom, ..current }));
        }
        let is_listed_first = |format: &text_file::FileFormat| format.encoding_label() == current.encoding_label();
        let others = formats.split_off(1).into_iter().filter(|format| !is_listed_first(format));
        let choices = std::iter::once((current, true))
            .chain(others.map(|format| (format, false)))
            .map(|(format, is_current)| Choice {
                label: format.encoding_label().to_owned(),
                detail: detail(format.encoding, is_current),
                action: Action::SaveWithEncoding { id, encoding: format.encoding, has_bom: format.has_bom },
            })
            .collect();
        self.quick_input = Some(QuickInput::choices("Select the encoding to save the file in", choices));
    }

    /// Reads the file again if it is open, asking first when that would lose changes.
    pub(super) fn open_with_encoding(&mut self, path: &Path, encoding: TextEncoding) {
        let Some(id) = self.buffers.find(path) else {
            if let Err(error) = self.buffers.open(path, Some(encoding), &self.theme.code, &self.settings) {
                self.report_failed_opening(path, &error);
                return;
            }
            self.open_file(path, None, false);
            self.explain_losses(path);
            return;
        };
        let Some(buffer) = self.buffers.get(id).filter(|buffer| buffer.document.is_dirty()) else {
            self.reopen_with_encoding(id, encoding);
            return;
        };
        self.dialog = Some(Dialog {
            title: format!("Reopen {} without your changes?", buffer.document.title()),
            detail: "Reading the file with another encoding drops your unsaved edits. This cannot be undone.".to_owned(),
            choices: vec![
                DialogChoice::new("Reopen", Action::ReopenWithEncoding { id, encoding }),
                DialogChoice::cancel(),
            ],
        });
    }

    /// Drops unsaved changes.
    pub(super) fn reopen_with_encoding(&mut self, id: BufferId, encoding: TextEncoding) {
        if self.read_again(id, Decoding::Chosen(encoding))
            && let Some(path) = self.buffers.get(id).and_then(|buffer| buffer.document.path()).map(PathBuf::from)
        {
            self.explain_losses(&path);
        }
    }

    /// Returns whether the file could be read. The text stays as it is otherwise.
    pub(super) fn read_again(&mut self, id: BufferId, decoding: Decoding) -> bool {
        let Some(buffer) = self.buffers.get_mut(id) else {
            return false;
        };
        let Some(path) = buffer.document.path() else {
            return false;
        };
        match text_file::load(path, decoding) {
            Ok(loaded) => {
                buffer.document.reload(loaded);
                buffer.has_disk_conflict = false;
                true
            }
            Err(error) => {
                self.notifications
                    .error(format!("Could not reload {}: {error}.", buffer.document.title()));
                false
            }
        }
    }

    pub(super) fn save_with_encoding(&mut self, id: BufferId, encoding: TextEncoding, has_bom: bool) {
        let Some(buffer) = self.buffers.get_mut(id) else {
            return;
        };
        buffer.document.set_encoding(encoding, has_bom);
        buffer.unsavable_revision = None;
        buffer.is_unencodable_reported = false;
        if buffer.document.path().is_some() {
            self.save_buffer(id);
        }
    }

    pub(super) fn save_despite_losses(&mut self, id: BufferId) {
        if let Some(buffer) = self.buffers.get_mut(id) {
            buffer.document.accept_losses();
            self.save_buffer(id);
        }
    }

    pub(super) fn report_failed_opening(&mut self, path: &Path, error: &LoadError) {
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        match error {
            LoadError::Invalid(encoding) if self.dialog.is_none() => {
                self.dialog = Some(Dialog {
                    title: format!("Which encoding does {name} have?"),
                    detail: format!(
                        "It was not opened, because it has bytes that are not valid {}. Some of the text would be lost.",
                        encoding.name()
                    ),
                    choices: vec![
                        DialogChoice::new("Select Encoding…", Action::ChooseEncodingForReading(path.to_path_buf())),
                        DialogChoice::cancel(),
                    ],
                });
            }
            _ => self.notifications.error(format!("Could not open {name}: {error}.")),
        }
    }

    pub(super) fn ask_to_save_despite_losses(&mut self, id: BufferId) {
        let Some(document) = self.buffers.get(id).map(|buffer| &buffer.document) else {
            return;
        };
        let Some(path) = document.path().map(PathBuf::from) else {
            return;
        };
        self.dialog = Some(Dialog {
            title: format!("Save {} and lose some of its text?", document.title()),
            detail: format!(
                "The file has bytes that are not valid {}, the encoding it was opened with. Saving replaces them for \
                 good. It was not saved yet.",
                document.encoding_on_disk().name()
            ),
            choices: vec![
                DialogChoice::new("Reopen with Encoding…", Action::ChooseEncodingForReading(path)),
                DialogChoice::cancel(),
                DialogChoice::new("Save Anyway", Action::SaveDespiteLosses(id)),
            ],
        });
    }

    pub(super) fn report_failed_save(&mut self, id: BufferId, error: &SaveError, trigger: SaveTrigger) {
        let Some(buffer) = self.buffers.get_mut(id) else {
            return;
        };
        let title = buffer.document.title();
        buffer.unsavable_revision = Some(buffer.document.revision());
        match (error, trigger) {
            (SaveError::Io(error), _) => self.notifications.error(format!("Could not save {title}: {error}")),
            (SaveError::Unencodable(character), SaveTrigger::User) => {
                self.dialog = Some(Dialog {
                    title: format!("Save {title} as UTF-8?"),
                    detail: format!("It was not saved, because {character}. UTF-8 can store all characters."),
                    choices: vec![
                        DialogChoice::new(
                            "Save as UTF-8",
                            Action::SaveWithEncoding { id, encoding: TextEncoding::Utf8, has_bom: false },
                        ),
                        DialogChoice::cancel(),
                    ],
                });
            }
            (SaveError::Unencodable(character), SaveTrigger::AutoSave) => {
                if !std::mem::replace(&mut buffer.is_unencodable_reported, true) {
                    self.notifications
                        .error(format!("{title} is not saved automatically, because {character}. Save it to choose."));
                }
            }
        }
    }

    fn explain_losses(&mut self, path: &Path) {
        let document = self.buffers.find(path).and_then(|id| self.buffers.get(id)).map(|buffer| &buffer.document);
        if let Some(document) = document.filter(|document| document.is_lossy()) {
            self.notifications.info(format!(
                "Some bytes of {} are not valid {}. They stay in the file until you save it.",
                document.title(),
                document.encoding_on_disk().name()
            ));
        }
    }
}

fn detail(encoding: TextEncoding, is_current: bool) -> String {
    let current = if is_current { ", current" } else { "" };
    format!("{}{current}", encoding.region())
}
