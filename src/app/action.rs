use std::ops::Range;
use std::path::PathBuf;

use serde_json::Value;

use super::command::Command;
use super::shortcut::Shortcut;
use crate::docking::{DockPanel, Edge, TabDropTarget, TabPosition};
use crate::editor::buffer::BufferId;
use crate::editor::text_encoding::TextEncoding;
use crate::git::{FileChange, GitOperation};
use crate::language::code_actions::CodeAction;
use crate::settings::Settings;
use crate::theme::ThemeKind;
use crate::ui::extension_page::ExtensionSection;

/// A place in a file. Lines and columns count from zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub line: usize,
    pub columns: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterQuitting {
    StayClosed,
    Restart,
}

/// A request from the interface, carried out after everything has been drawn.
#[derive(Clone, Debug)]
pub enum Action {
    Run(Command),
    OpenFile {
        path: PathBuf,
        location: Option<Location>,
        /// Previews share one tab until the file is edited or opened for good.
        is_preview: bool,
    },
    OpenFolder(PathBuf),
    SetFolderTrust { path: PathBuf, is_trusted: bool },
    OpenDiff(PathBuf),
    GoTo(Location),
    ActivateTab { group: usize, tab: usize },
    PinTab { group: usize, tab: usize },
    CloseTab { group: usize, tab: usize },
    CloseOtherTabs { group: usize, tab: usize },
    DockTab { from: TabPosition, target: TabDropTarget },
    DockPanel { panel: DockPanel, edge: Edge },
    FocusGroup(usize),
    /// Closes buffers without asking about unsaved changes.
    DiscardBuffers(Vec<BufferId>),
    SaveAndClose(Vec<BufferId>),
    ReloadBuffer(BufferId),
    OverwriteFile(BufferId),
    CreateFile { parent: PathBuf, name: String },
    CreateFolder { parent: PathBuf, name: String },
    Rename { path: PathBuf, name: String },
    AskToDelete(PathBuf),
    Delete(PathBuf),
    RevealInFileManager(PathBuf),
    RevealInExplorer(PathBuf),
    CopyText(String),
    OpenTerminalIn(PathBuf),
    Git(GitOperation),
    AskToDiscard(Vec<FileChange>),
    DiscardChanges(Vec<FileChange>),
    FindInFolder(PathBuf),
    AskToReplaceInFiles,
    ReplaceInFiles,
    ChangeSettings(Box<Settings>),
    /// Waits for keys to change a shortcut of the command, or to add one.
    RecordShortcut { command: Command, replaced: Option<Shortcut> },
    /// Replaces all shortcuts of the command.
    ChangeShortcuts { command: Command, shortcuts: Vec<Shortcut> },
    SetTheme(ThemeKind),
    SetLanguage(&'static str),
    ToggleLineEnding,
    ChooseEncodingForReading(PathBuf),
    ChooseEncodingForSaving(BufferId),
    /// Asks before unsaved changes would get lost.
    OpenWithEncoding { path: PathBuf, encoding: TextEncoding },
    /// Loses unsaved changes.
    ReopenWithEncoding { id: BufferId, encoding: TextEncoding },
    SaveWithEncoding { id: BufferId, encoding: TextEncoding, has_bom: bool },
    /// Replaces bytes of the file that could not be read.
    SaveDespiteLosses(BufferId),
    /// One of those that were offered last.
    ChangeCode(CodeAction),
    CloseReferences,
    SetIndentation { uses_spaces: bool, width: usize },
    /// Extensions are named by their folder, which is also their id in the marketplace.
    OpenExtension { id: String, section: ExtensionSection },
    AskToInstallExtension(String),
    /// Also replaces an earlier version.
    InstallExtension(String),
    UninstallExtension(String),
    ChangeExtensionSetting { id: String, key: String, value: Value },
    ResetExtensionSettings(String),
    InstallUpdate,
    OpenDownloadPage,
    OpenReleaseNotes,
    Restart,
    /// Loses unsaved changes.
    Quit(AfterQuitting),
    SaveAllAndQuit(AfterQuitting),
}
