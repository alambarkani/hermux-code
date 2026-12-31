use std::path::Path;

use eframe::egui::{Event, ViewportCommand};

use super::HermuxApp;
use super::action::{Action, Location};
use super::command::{Command, KeyLookup, Scope, find_command};
use super::shortcut::KeyPress;
use crate::editor::highlighter::{line_comment_prefix, syntax_names};
use crate::git::GitOperation;
use crate::settings::Settings;
use crate::theme::ThemeKind;
use crate::ui::activity_bar::SideView;
use crate::ui::dialog::{Dialog, DialogChoice};
use crate::ui::editor::editor_id;
use crate::docking::{DockPanel, Edge};
use crate::ui::panels::terminal::TerminalPanel;
use crate::ui::quick_input::{Choice, QuickInput};
use crate::workspace::relative_label;

const ZOOM_STEP: f32 = 1.1;

impl HermuxApp {
    /// Runs commands for pressed shortcuts and hides those keys from the widgets.
    pub(super) fn handle_shortcuts(&mut self) {
        if self.dialog.is_some() || eframe::egui::Popup::is_any_open(&self.context) {
            return;
        }
        let focused = self.context.memory(|memory| memory.focused());
        let is_terminal_focused = focused == Some(TerminalPanel::focus_id());
        let is_editor_focused = focused == Some(editor_id(self.groups.active_index()));
        let is_active = |scope| match scope {
            Scope::Always => true,
            Scope::Window => !is_terminal_focused,
            Scope::Editor => is_editor_focused,
        };
        let mut pending = self.pending_key;
        let mut commands = Vec::new();
        self.context.input_mut(|input| {
            input.events.retain(|event| {
                let Event::Key { key, pressed: true, modifiers, .. } = event else {
                    return true;
                };
                let press = KeyPress::new(*modifiers, *key);
                let was_waiting = pending.is_some();
                match find_command(pending.take(), press, is_active) {
                    KeyLookup::Run(command) => {
                        commands.push(command);
                        false
                    }
                    KeyLookup::WaitForSecond => {
                        pending = Some(press);
                        false
                    }
                    KeyLookup::None => !was_waiting,
                }
            });
            // The second key of a shortcut such as Ctrl+K S must not be typed as well.
            if self.pending_key.is_some() && !commands.is_empty() {
                input.events.retain(|event| !matches!(event, Event::Text(_)));
            }
        });
        self.pending_key = pending;
        for command in commands {
            self.quick_input = None;
            self.symbol_rename = None;
            self.run(command);
        }
    }

    pub(super) fn run(&mut self, command: Command) {
        match command {
            Command::NewFile => {
                let id = self.buffers.open_untitled(&self.theme.code, &self.settings);
                self.groups.show_buffer(id, false);
            }
            Command::OpenFile => {
                if let Some(paths) = self.file_dialog().pick_files() {
                    self.open_paths(paths);
                }
            }
            Command::OpenFolder => {
                if let Some(path) = self.file_dialog().pick_folder() {
                    self.open_folder(&path);
                }
            }
            Command::OpenRecent => self.choose_recent_folder(),
            Command::CloseFolder => {
                self.save_session();
                self.folder = None;
                self.start_language_servers();
                self.search.search.clear();
                self.groups.close_tabs_without_buffers();
            }
            Command::ManageFolderTrust => self.manage_folder_trust(),
            Command::Save => {
                if let Some(id) = self.active_buffer_id() {
                    self.save_buffer(id);
                }
            }
            Command::SaveAs => {
                if let Some(id) = self.active_buffer_id() {
                    self.save_buffer_as(id);
                }
            }
            Command::SaveAll => {
                self.save_all();
            }
            Command::RevertFile => {
                if let Some(id) = self.active_buffer_id() {
                    self.reload_buffer(id);
                }
            }
            Command::CloseEditor => {
                let tab = self.groups.active_group().active;
                self.close_tabs(self.groups.active_index(), vec![tab]);
            }
            Command::CloseAllEditors => {
                for group in (0..self.groups.len()).rev() {
                    let count = self.groups.iter().nth(group).map_or(0, |group| group.tabs.len());
                    self.close_tabs(group, (0..count).collect());
                }
            }
            Command::ReopenClosedEditor => {
                if let Some(path) = self.closed_files.pop() {
                    self.open_file(&path, None, false);
                }
            }
            Command::Exit => self.context.send_viewport_cmd(ViewportCommand::Close),
            Command::Paste => {
                self.groups.focus_editor();
                self.context.send_viewport_cmd(ViewportCommand::RequestPaste);
            }
            Command::Find => self.open_find(false),
            Command::Replace => self.open_find(true),
            Command::FindNext => self.find_next(true),
            Command::FindPrevious => self.find_next(false),
            Command::FindInFiles => self.show_search(false),
            Command::ReplaceInFiles => self.show_search(true),
            Command::RenameSymbol => self.start_symbol_rename(),
            Command::ShowSuggestions => self.request_suggestions(),
            Command::ShowParameters => self.request_parameters(),
            Command::GoToNextProblem => self.go_to_problem(true),
            Command::GoToPreviousProblem => self.go_to_problem(false),
            Command::ShowProblems => self.choose_problem(),
            Command::GoToDefinition => self.go_to_definition(),
            Command::ShowExplanation => self.request_explanation(),
            Command::CommandPalette => self.quick_input = Some(QuickInput::anything(">")),
            Command::ShowExplorer => self.show_side_view(SideView::Explorer),
            Command::ShowSourceControl => self.show_side_view(SideView::SourceControl),
            Command::ShowExtensions => self.show_side_view(SideView::Extensions),
            Command::ToggleSidebar => self.is_sidebar_visible = !self.is_sidebar_visible,
            Command::TogglePanel => self.toggle_panel(),
            Command::MoveSidebarLeft => self.panel_placement.dock(DockPanel::SideBar, Edge::Left),
            Command::MoveSidebarRight => self.panel_placement.dock(DockPanel::SideBar, Edge::Right),
            Command::MovePanelToBottom => self.panel_placement.dock(DockPanel::Terminal, Edge::Bottom),
            Command::MovePanelLeft => self.panel_placement.dock(DockPanel::Terminal, Edge::Left),
            Command::MovePanelRight => self.panel_placement.dock(DockPanel::Terminal, Edge::Right),
            Command::MovePanelToTop => self.panel_placement.dock(DockPanel::Terminal, Edge::Top),
            Command::SplitEditor => self.groups.split(Edge::Right),
            Command::SplitEditorDown => self.groups.split(Edge::Bottom),
            Command::FocusFirstGroup | Command::FocusSecondGroup => {
                self.groups.focus(usize::from(command == Command::FocusSecondGroup));
                self.groups.focus_editor();
            }
            Command::ToggleMinimap => self.change_settings(Settings {
                minimap: !self.settings.minimap,
                ..self.settings.clone()
            }),
            Command::ToggleWordWrap => self.change_settings(Settings {
                word_wrap: !self.settings.word_wrap,
                ..self.settings.clone()
            }),
            Command::ToggleBreadcrumbs => self.change_settings(Settings {
                breadcrumbs: !self.settings.breadcrumbs,
                ..self.settings.clone()
            }),
            Command::ToggleFullScreen => {
                let is_full = self.context.input(|input| input.viewport().fullscreen.unwrap_or(false));
                self.context.send_viewport_cmd(ViewportCommand::Fullscreen(!is_full));
            }
            Command::ZoomIn => self.zoom(ZOOM_STEP),
            Command::ZoomOut => self.zoom(1.0 / ZOOM_STEP),
            Command::ResetZoom => self.context.set_zoom_factor(1.0),
            Command::ChangeLanguage => self.choose_language(),
            Command::QuickOpen => self.open_quick_input(""),
            Command::GoToSymbol => self.open_quick_input("@"),
            Command::GoToLine => self.open_quick_input(":"),
            Command::GoBack | Command::GoForward => {
                let place = if command == Command::GoBack {
                    self.history.go_back()
                } else {
                    self.history.go_forward()
                };
                if let Some(place) = place {
                    let location = Location {
                        line: place.line,
                        columns: place.column..place.column,
                    };
                    self.open_file(&place.path, Some(&location), true);
                }
            }
            Command::NextEditor => self.groups.cycle(true),
            Command::PreviousEditor => self.groups.cycle(false),
            Command::ToggleTerminal => {
                let is_focused = self
                    .context
                    .memory(|memory| memory.has_focus(TerminalPanel::focus_id()));
                if self.is_panel_visible && !is_focused {
                    self.terminals.request_focus();
                } else {
                    self.toggle_panel();
                }
            }
            Command::NewTerminal => {
                let root = self.root().map(Path::to_path_buf);
                self.open_terminal(root.as_deref());
            }
            Command::CloseTerminal => {
                self.terminals.close_active();
                if self.terminals.is_empty() {
                    self.is_panel_visible = false;
                    self.groups.focus_editor();
                }
            }
            Command::ClearTerminal => self.terminals.clear_active(),
            Command::OpenSettings => self.groups.show_settings(),
            Command::OpenSettingsFile => self.open_settings_file(),
            Command::SelectTheme => self.choose_theme(),
            Command::OpenExtensionsFolder => self.open_extensions_folder(),
            Command::ReloadExtensions => self.reload_extensions(),
            Command::CheckForUpdates => self.check_for_updates(),
            Command::OpenCrashLog => self.open_crash_log(),
            Command::ShowAbout => self.show_about(),
            Command::GitInitialize
            | Command::GitRefresh
            | Command::GitStageAll
            | Command::GitUnstageAll
            | Command::GitSwitchBranch
            | Command::GitCreateBranch
            | Command::GitFetch
            | Command::GitPull
            | Command::GitPush
            | Command::GitShowChanges => self.run_git_command(command),
            _ => self.run_in_editor(command),
        }
    }

    /// Commands that edit the active document or move its cursors.
    fn run_in_editor(&mut self, command: Command) {
        let Some(tab) = self.groups.active_tab_mut() else {
            return;
        };
        let Some(buffer) = tab.buffer_id().and_then(|id| self.buffers.get_mut(id)) else {
            return;
        };
        let indentation = buffer.indentation;
        let comment = line_comment_prefix(buffer.highlighter.syntax_name());
        let document = &mut buffer.document;
        document.break_undo_group();
        match command {
            Command::Undo => document.undo(),
            Command::Redo => document.redo(),
            Command::Cut => self.context.copy_text(document.cut_text()),
            Command::Copy => self.context.copy_text(document.copy_text()),
            Command::ToggleLineComment => match comment {
                Some(prefix) => document.toggle_line_comment(prefix),
                None => self
                    .notifications
                    .info("This language has no line comments, so there is nothing to toggle."),
            },
            Command::SelectAll => document.select_all(),
            Command::SelectLine => {
                let last = document.line_of(document.primary().end());
                let first = document.line_selection(document.line_of(document.primary().start()));
                let last = document.line_selection(last);
                document.set_selection(crate::editor::selection::Selection::new(first.start(), last.end()));
            }
            Command::DuplicateLines => document.duplicate_lines(),
            Command::MoveLinesUp => document.move_lines(true),
            Command::MoveLinesDown => document.move_lines(false),
            Command::DeleteLines => document.delete_lines(),
            Command::InsertLineBelow => document.insert_line_below(indentation),
            Command::IndentLines => document.indent_lines(indentation),
            Command::OutdentLines => document.outdent(indentation),
            Command::AddCursorAbove => document.add_cursor_vertically(true),
            Command::AddCursorBelow => document.add_cursor_vertically(false),
            Command::SelectNextOccurrence => document.select_next_occurrence(),
            Command::SelectAllOccurrences => document.select_all_occurrences(),
            Command::GoToBracket => {
                if let Some((open, close)) = document.matching_brackets() {
                    let head = document.primary().head;
                    let is_at_open = head == open || head == open + 1;
                    let target = if is_at_open { close } else { open };
                    document.set_selection(crate::editor::selection::Selection::caret(target));
                }
            }
            _ => return,
        }
        // Selecting everything should not jump to the end of the file.
        if command != Command::SelectAll {
            tab.view.reveal_nearest();
        }
        tab.view.request_focus();
    }

    fn run_git_command(&mut self, command: Command) {
        let Some(folder) = &self.folder else {
            self.notifications.info("Open a folder to use Git.");
            return;
        };
        if !folder.is_trusted() {
            self.manage_folder_trust();
            return;
        }
        if command == Command::GitRefresh || !folder.repository.has_loaded() {
            folder.repository.refresh();
            return;
        }
        let status = folder.repository.status();
        let paths = |changes: &[crate::git::FileChange]| changes.iter().map(|change| change.path.clone()).collect();
        let operation = match (command, status) {
            (Command::GitInitialize, None) => GitOperation::Initialize,
            (Command::GitInitialize, Some(_)) => {
                self.notifications.info("This folder is already a Git repository.");
                return;
            }
            (_, None) => {
                self.notifications.info("The open folder is not a Git repository.");
                return;
            }
            (Command::GitStageAll, Some(status)) => GitOperation::Stage(paths(&status.unstaged)),
            (Command::GitUnstageAll, Some(status)) => GitOperation::Unstage(paths(&status.staged)),
            (Command::GitFetch, Some(_)) => GitOperation::Fetch,
            (Command::GitPull, Some(_)) => GitOperation::Pull,
            (Command::GitPush, Some(status)) => GitOperation::Push {
                sets_upstream: status.upstream.is_none(),
            },
            (Command::GitSwitchBranch, Some(_)) => {
                self.choose_branch();
                return;
            }
            (Command::GitCreateBranch, Some(_)) => {
                self.quick_input = Some(QuickInput::prompt("Name of the new branch", |name| {
                    Action::Git(GitOperation::CreateBranch(name.replace(' ', "-")))
                }));
                return;
            }
            (Command::GitShowChanges, Some(_)) => {
                if let Some(path) = self.active_path() {
                    self.open_diff(&path);
                }
                return;
            }
            _ => return,
        };
        self.run_git(operation);
    }

    fn file_dialog(&self) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new();
        match self.root() {
            Some(root) => dialog.set_directory(root),
            None => dialog,
        }
    }

    fn zoom(&self, factor: f32) {
        let zoom = (self.context.zoom_factor() * factor).clamp(0.5, 3.0);
        self.context.set_zoom_factor(zoom);
    }

    fn open_find(&mut self, with_replace: bool) {
        let Some(tab) = self.groups.active_tab_mut() else {
            return;
        };
        if let Some(buffer) = tab.buffer_id().and_then(|id| self.buffers.get(id)) {
            tab.view.find.open(&buffer.document, with_replace);
        }
    }

    fn find_next(&mut self, forward: bool) {
        let Some(tab) = self.groups.active_tab_mut() else {
            return;
        };
        if let Some(buffer) = tab.buffer_id().and_then(|id| self.buffers.get_mut(id)) {
            let find = &mut tab.view.find;
            find.is_open = true;
            find.go_to_match(&mut buffer.document, forward);
            tab.view.reveal_centered();
        }
    }

    fn show_side_view(&mut self, view: SideView) {
        self.side_view = view;
        self.is_sidebar_visible = true;
    }

    fn show_search(&mut self, with_replace: bool) {
        let selected = self
            .active_buffer_id()
            .and_then(|id| self.buffers.get(id))
            .map(|buffer| buffer.document.slice(buffer.document.primary().range()))
            .filter(|text| !text.is_empty() && !text.contains('\n'));
        self.search.open(selected, with_replace);
        self.show_side_view(SideView::Search);
    }

    pub(super) fn find_in_folder(&mut self, folder: &Path) {
        self.search.include_only_folder(&relative_label(self.root(), folder));
        self.show_search(false);
    }

    fn toggle_panel(&mut self) {
        if self.is_panel_visible {
            self.is_panel_visible = false;
            self.groups.focus_editor();
        } else {
            self.show_terminal();
        }
    }

    /// Shows the panel, starting a terminal if there is none.
    pub(super) fn show_terminal(&mut self) {
        if self.terminals.is_empty() {
            let root = self.root().map(Path::to_path_buf);
            self.open_terminal(root.as_deref());
        } else {
            self.is_panel_visible = true;
            self.terminals.request_focus();
        }
    }

    pub(super) fn open_terminal(&mut self, folder: Option<&Path>) {
        match self.terminals.open(&self.context, &self.settings.terminal_shell, folder) {
            Ok(()) => self.is_panel_visible = true,
            Err(error) => self.notifications.error(format!("{error:#}")),
        }
    }

    fn open_quick_input(&mut self, prefix: &str) {
        if let Some(folder) = &mut self.folder {
            folder.refresh_index(&self.context);
        }
        self.quick_input = Some(QuickInput::anything(prefix));
    }

    fn open_settings_file(&mut self) {
        let path = self.config.settings_path();
        if !path.exists() {
            self.change_settings(self.settings.clone());
        }
        self.open_file(&path, None, false);
    }

    fn open_crash_log(&mut self) {
        let path = self.config.crash_log_path();
        if path.exists() {
            self.open_file(&path, None, false);
        } else {
            self.notifications.info("No crashes have been recorded.");
        }
    }

    fn choose_theme(&mut self) {
        let choices = ThemeKind::ALL
            .into_iter()
            .map(|kind| Choice {
                label: kind.label().to_owned(),
                detail: if kind == self.settings.theme { "current" } else { "" }.to_owned(),
                action: Action::SetTheme(kind),
            })
            .collect();
        self.quick_input = Some(QuickInput::choices("Select a color theme", choices));
    }

    fn choose_language(&mut self) {
        let choices = syntax_names()
            .into_iter()
            .map(|name| Choice {
                label: name.to_owned(),
                detail: String::new(),
                action: Action::SetLanguage(name),
            })
            .collect();
        self.quick_input = Some(QuickInput::choices("Select a language", choices));
    }

    fn choose_branch(&mut self) {
        let Some(folder) = &self.folder else {
            return;
        };
        let current = folder.repository.status().and_then(|status| status.branch.clone());
        let mut choices = vec![Choice {
            label: "Create new branch…".to_owned(),
            detail: String::new(),
            action: Action::Run(Command::GitCreateBranch),
        }];
        choices.extend(folder.repository.branches().iter().map(|branch| Choice {
            label: branch.clone(),
            detail: if Some(branch) == current.as_ref() { "current" } else { "" }.to_owned(),
            action: Action::Git(GitOperation::SwitchBranch(branch.clone())),
        }));
        self.quick_input = Some(QuickInput::choices("Select a branch to switch to", choices));
    }

    fn choose_recent_folder(&mut self) {
        let choices: Vec<Choice> = self
            .session
            .recent_folders
            .iter()
            .map(|folder| Choice {
                label: folder
                    .file_name()
                    .unwrap_or(folder.as_os_str())
                    .to_string_lossy()
                    .into_owned(),
                detail: folder.parent().unwrap_or(folder).display().to_string(),
                action: Action::OpenFolder(folder.clone()),
            })
            .collect();
        self.quick_input = Some(QuickInput::choices("Select a folder to open", choices));
    }

    fn show_about(&mut self) {
        self.dialog = Some(Dialog {
            title: "HermuxCode".to_owned(),
            detail: format!(
                "Version {}, the native edition built with Rust and egui.",
                env!("CARGO_PKG_VERSION")
            ),
            choices: vec![DialogChoice {
                label: "OK".to_owned(),
                action: None,
            }],
        });
    }
}
