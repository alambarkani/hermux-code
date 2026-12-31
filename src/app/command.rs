use eframe::egui::Key;

use super::shortcut::{
    KeyPress, Shortcut, after_ctrl_k, alt, ctrl, ctrl_alt, ctrl_shift, plain, shift, shift_alt,
};

/// Where a command's shortcut is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Everywhere, even while a terminal has the keyboard.
    Always,
    /// Everywhere except in terminals, whose programs may need the key themselves.
    Window,
    /// Only while a text editor has the keyboard.
    Editor,
}

macro_rules! commands {
    ($($name:ident: $scope:ident, $label:literal, [$($shortcut:expr),*];)*) => {
        /// Everything that can be started from a menu, the command palette or a shortcut.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[expect(clippy::enum_variant_names, reason = "CommandPalette is the usual name")]
        pub enum Command { $($name),* }

        impl Command {
            pub const ALL: &'static [Self] = &[$(Self::$name),*];

            /// Name with its category, as shown in the command palette.
            pub fn label(self) -> &'static str {
                match self { $(Self::$name => $label),* }
            }

            pub fn scope(self) -> Scope {
                match self { $(Self::$name => Scope::$scope),* }
            }

            pub fn shortcuts(self) -> &'static [Shortcut] {
                match self { $(Self::$name => const { &[$($shortcut),*] }),* }
            }
        }
    };
}

commands! {
    NewFile: Window, "File: New Text File", [ctrl(Key::N)];
    OpenFile: Window, "File: Open File…", [ctrl(Key::O)];
    OpenFolder: Window, "File: Open Folder…", [after_ctrl_k(ctrl(Key::O))];
    OpenRecent: Window, "File: Open Recent…", [];
    CloseFolder: Window, "File: Close Folder", [];
    ManageFolderTrust: Window, "File: Manage Folder Trust…", [];
    Save: Window, "File: Save", [ctrl(Key::S)];
    SaveAs: Window, "File: Save As…", [ctrl_shift(Key::S)];
    SaveAll: Window, "File: Save All", [after_ctrl_k(plain(Key::S))];
    RevertFile: Window, "File: Revert File", [];
    CloseEditor: Window, "File: Close Editor", [ctrl(Key::W), ctrl(Key::F4)];
    CloseAllEditors: Window, "File: Close All Editors", [after_ctrl_k(ctrl(Key::W))];
    ReopenClosedEditor: Window, "File: Reopen Closed Editor", [ctrl_shift(Key::T)];
    Exit: Window, "File: Exit", [];
    Undo: Editor, "Edit: Undo", [ctrl(Key::Z)];
    Redo: Editor, "Edit: Redo", [ctrl(Key::Y), ctrl_shift(Key::Z)];
    Cut: Editor, "Edit: Cut", [ctrl(Key::X)];
    Copy: Editor, "Edit: Copy", [ctrl(Key::C)];
    Paste: Editor, "Edit: Paste", [ctrl(Key::V)];
    Find: Window, "Edit: Find", [ctrl(Key::F)];
    Replace: Window, "Edit: Replace", [ctrl(Key::H)];
    FindNext: Window, "Edit: Find Next", [plain(Key::F3)];
    FindPrevious: Window, "Edit: Find Previous", [shift(Key::F3)];
    FindInFiles: Always, "Edit: Find in Files", [ctrl_shift(Key::F)];
    ReplaceInFiles: Always, "Edit: Replace in Files", [ctrl_shift(Key::H)];
    RenameSymbol: Editor, "Edit: Rename Symbol…", [plain(Key::F2)];
    ShowSuggestions: Editor, "Edit: Show Suggestions", [ctrl(Key::Space)];
    ShowParameters: Editor, "Edit: Show Parameter Hints", [ctrl_shift(Key::Space)];
    ShowExplanation: Editor, "Edit: Explain Symbol", [after_ctrl_k(ctrl(Key::I))];
    ToggleLineComment: Editor, "Edit: Toggle Line Comment", [ctrl(Key::Slash)];
    SelectAll: Editor, "Selection: Select All", [ctrl(Key::A)];
    SelectLine: Editor, "Selection: Select Line", [ctrl(Key::L)];
    DuplicateLines: Editor, "Selection: Copy Line Down", [shift_alt(Key::ArrowDown)];
    MoveLinesUp: Editor, "Selection: Move Line Up", [alt(Key::ArrowUp)];
    MoveLinesDown: Editor, "Selection: Move Line Down", [alt(Key::ArrowDown)];
    DeleteLines: Editor, "Selection: Delete Line", [ctrl_shift(Key::K)];
    InsertLineBelow: Editor, "Selection: Insert Line Below", [ctrl(Key::Enter)];
    IndentLines: Editor, "Selection: Indent Line", [ctrl(Key::CloseBracket)];
    OutdentLines: Editor, "Selection: Outdent Line", [ctrl(Key::OpenBracket)];
    AddCursorAbove: Editor, "Selection: Add Cursor Above", [ctrl_alt(Key::ArrowUp)];
    AddCursorBelow: Editor, "Selection: Add Cursor Below", [ctrl_alt(Key::ArrowDown)];
    SelectNextOccurrence: Editor, "Selection: Add Next Occurrence", [ctrl(Key::D)];
    SelectAllOccurrences: Editor, "Selection: Select All Occurrences", [ctrl_shift(Key::L)];
    CommandPalette: Always, "View: Command Palette…", [ctrl_shift(Key::P), plain(Key::F1)];
    ShowExplorer: Always, "View: Explorer", [ctrl_shift(Key::E)];
    ShowSourceControl: Always, "View: Source Control", [ctrl_shift(Key::G)];
    ShowExtensions: Always, "View: Extensions", [ctrl_shift(Key::X)];
    ToggleSidebar: Always, "View: Toggle Side Bar", [ctrl(Key::B)];
    MoveSidebarLeft: Always, "View: Move Side Bar Left", [];
    MoveSidebarRight: Always, "View: Move Side Bar Right", [];
    TogglePanel: Always, "View: Toggle Panel", [ctrl(Key::J)];
    MovePanelToBottom: Always, "View: Move Panel to Bottom", [];
    MovePanelLeft: Always, "View: Move Panel Left", [];
    MovePanelRight: Always, "View: Move Panel Right", [];
    MovePanelToTop: Always, "View: Move Panel to Top", [];
    SplitEditor: Window, "View: Split Editor", [ctrl(Key::Backslash)];
    SplitEditorDown: Window, "View: Split Editor Down", [after_ctrl_k(ctrl(Key::Backslash))];
    FocusFirstGroup: Window, "View: Focus First Editor Group", [ctrl(Key::Num1)];
    FocusSecondGroup: Window, "View: Focus Second Editor Group", [ctrl(Key::Num2)];
    ToggleMinimap: Window, "View: Toggle Minimap", [];
    ToggleWordWrap: Window, "View: Toggle Word Wrap", [alt(Key::Z)];
    ToggleBreadcrumbs: Window, "View: Toggle Breadcrumbs", [];
    ToggleFullScreen: Always, "View: Toggle Full Screen", [plain(Key::F11)];
    ZoomIn: Always, "View: Zoom In", [ctrl(Key::Equals), ctrl(Key::Plus), ctrl_shift(Key::Plus)];
    ZoomOut: Always, "View: Zoom Out", [ctrl(Key::Minus)];
    ResetZoom: Always, "View: Reset Zoom", [ctrl(Key::Num0)];
    ChangeLanguage: Window, "View: Change Language Mode", [after_ctrl_k(plain(Key::M))];
    ChangeEncoding: Window, "View: Change File Encoding…", [];
    QuickOpen: Always, "Go: Go to File…", [ctrl(Key::P)];
    GoToSymbol: Window, "Go: Go to Symbol in Editor…", [ctrl_shift(Key::O)];
    GoToDefinition: Editor, "Go: Go to Definition", [plain(Key::F12)];
    GoToLine: Window, "Go: Go to Line…", [ctrl(Key::G)];
    GoToNextProblem: Window, "Go: Next Problem", [plain(Key::F8)];
    GoToPreviousProblem: Window, "Go: Previous Problem", [shift(Key::F8)];
    ShowProblems: Window, "Go: Go to Problem…", [ctrl_shift(Key::M)];
    GoToBracket: Editor, "Go: Go to Bracket", [ctrl_shift(Key::Backslash)];
    GoBack: Window, "Go: Back", [alt(Key::ArrowLeft)];
    GoForward: Window, "Go: Forward", [alt(Key::ArrowRight)];
    NextEditor: Window, "Go: Next Editor", [ctrl(Key::PageDown), ctrl(Key::Tab)];
    PreviousEditor: Window, "Go: Previous Editor", [ctrl(Key::PageUp), ctrl_shift(Key::Tab)];
    ToggleTerminal: Always, "Terminal: Toggle Terminal", [ctrl(Key::Backtick)];
    NewTerminal: Always, "Terminal: New Terminal", [ctrl_shift(Key::Backtick)];
    CloseTerminal: Always, "Terminal: Kill Terminal", [];
    ClearTerminal: Always, "Terminal: Clear", [];
    GitInitialize: Window, "Git: Initialize Repository", [];
    GitRefresh: Window, "Git: Refresh", [];
    GitStageAll: Window, "Git: Stage All Changes", [];
    GitUnstageAll: Window, "Git: Unstage All Changes", [];
    GitSwitchBranch: Window, "Git: Switch Branch…", [];
    GitCreateBranch: Window, "Git: Create Branch…", [];
    GitFetch: Window, "Git: Fetch", [];
    GitPull: Window, "Git: Pull", [];
    GitPush: Window, "Git: Push", [];
    GitShowChanges: Window, "Git: Show File Changes", [];
    OpenSettings: Always, "Preferences: Open Settings", [ctrl(Key::Comma)];
    OpenSettingsFile: Window, "Preferences: Open Settings File", [];
    OpenShortcuts: Window, "Preferences: Open Keyboard Shortcuts", [after_ctrl_k(ctrl(Key::S))];
    OpenShortcutsFile: Window, "Preferences: Open Keyboard Shortcuts File", [];
    SelectTheme: Window, "Preferences: Color Theme", [after_ctrl_k(ctrl(Key::T))];
    OpenExtensionsFolder: Window, "Extensions: Open Extensions Folder", [];
    ReloadExtensions: Window, "Extensions: Reload Extensions", [];
    CheckForUpdates: Window, "Help: Check for Updates…", [];
    OpenCrashLog: Window, "Help: Open Crash Log", [];
    ShowAbout: Window, "Help: About", [];
}

impl Command {
    /// Name without its category, as shown in menus.
    pub fn menu_label(self) -> &'static str {
        let label = self.label();
        label.split_once(": ").map_or(label, |(_, name)| name)
    }

    pub fn shortcut_label(self) -> Option<String> {
        self.shortcuts().first().map(|shortcut| shortcut.label())
    }

    /// The clipboard keys reach the focused widget as clipboard events instead of key presses.
    fn is_handled_by_clipboard(self) -> bool {
        matches!(self, Self::Cut | Self::Copy | Self::Paste)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum KeyLookup {
    Run(Command),
    /// The key press starts a two-part shortcut.
    WaitForSecond,
    None,
}

pub fn find_command(
    pending: Option<KeyPress>,
    pressed: KeyPress,
    is_active: impl Fn(Scope) -> bool,
) -> KeyLookup {
    let candidates = || {
        Command::ALL
            .iter()
            .filter(|command| is_active(command.scope()) && !command.is_handled_by_clipboard())
            .flat_map(|command| command.shortcuts().iter().map(|shortcut| (*command, *shortcut)))
    };
    if let Some(first) = pending {
        return candidates()
            .find(|(_, shortcut)| shortcut.first == first && shortcut.second == Some(pressed))
            .map_or(KeyLookup::None, |(command, _)| KeyLookup::Run(command));
    }
    let matching = || candidates().filter(|(_, shortcut)| shortcut.first == pressed);
    if let Some((command, _)) = matching().find(|(_, shortcut)| shortcut.second.is_none()) {
        KeyLookup::Run(command)
    } else if matching().next().is_some() {
        KeyLookup::WaitForSecond
    } else {
        KeyLookup::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    fn press(modifiers: Modifiers, key: Key) -> KeyPress {
        KeyPress::new(modifiers, key)
    }

    #[test]
    fn no_shortcut_is_used_twice() {
        let mut seen: Vec<(Shortcut, Command)> = Vec::new();
        for command in Command::ALL {
            for shortcut in command.shortcuts() {
                let other = seen.iter().find(|(used, _)| used == shortcut);
                assert_eq!(other, None, "{command:?} uses {}", shortcut.label());
                seen.push((*shortcut, *command));
            }
        }
    }

    #[test]
    fn two_part_shortcuts_need_both_presses() {
        let first = press(Modifiers::CTRL, Key::K);
        let second = press(Modifiers::CTRL, Key::O);
        assert_eq!(find_command(None, first, |_| true), KeyLookup::WaitForSecond);
        assert_eq!(
            find_command(Some(first), second, |_| true),
            KeyLookup::Run(Command::OpenFolder)
        );
        assert_eq!(
            find_command(None, second, |_| true),
            KeyLookup::Run(Command::OpenFile)
        );
    }

    #[test]
    fn terminals_keep_keys_that_shells_use() {
        let in_terminal = |scope| scope == Scope::Always;
        let undo = press(Modifiers::CTRL, Key::Z);
        assert_eq!(find_command(None, undo, in_terminal), KeyLookup::None);
        let toggle = press(Modifiers::CTRL, Key::Backtick);
        assert_eq!(
            find_command(None, toggle, in_terminal),
            KeyLookup::Run(Command::ToggleTerminal)
        );
    }
}
