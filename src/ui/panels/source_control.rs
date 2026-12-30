use eframe::egui::{
    Align, Id, Key, Layout, Modifiers, Popup, RichText, ScrollArea, TextEdit, Ui, UiBuilder, vec2,
};

use super::header;
use crate::app::action::Action;
use crate::app::command::Command;
use crate::git::{ChangeKind, FileChange, GitOperation, GitRepository, GitStatus};
use crate::theme::ColorTheme;
use crate::ui::diff_view::change_color;
use crate::ui::title_bar::command_menu_item;
use crate::ui::widgets::{ListRow, icon_button, primary_button};
use crate::ui::{fonts, icons, style};

/// Shows changed files and commits them.
#[derive(Default)]
pub struct SourceControlPanel {
    pub message: String,
    is_staged_collapsed: bool,
    is_changes_collapsed: bool,
    selected: Option<(bool, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Staged,
    Changes,
}

impl SourceControlPanel {
    pub fn show(&mut self, ui: &mut Ui, theme: &ColorTheme, repository: Option<&GitRepository>, actions: &mut Vec<Action>) {
        header(ui, theme, "Source Control", |ui| {
            if repository.is_none_or(|repository| repository.status().is_none()) {
                return;
            }
            let more = icon_button(ui, theme, icons::ELLIPSIS, "More Actions");
            Popup::menu(&more).show(|ui| {
                let sections: [&[Command]; 3] = [
                    &[Command::GitPull, Command::GitPush, Command::GitFetch],
                    &[Command::GitSwitchBranch, Command::GitCreateBranch],
                    &[Command::GitStageAll, Command::GitUnstageAll],
                ];
                for (index, commands) in sections.into_iter().enumerate() {
                    if index > 0 {
                        ui.separator();
                    }
                    for command in commands {
                        command_menu_item(ui, *command, actions);
                    }
                }
            });
            if icon_button(ui, theme, icons::REFRESH, "Refresh").clicked() {
                actions.push(Action::Run(Command::GitRefresh));
            }
        });
        let Some(repository) = repository else {
            hint(ui, theme, "Open a folder to use source control.");
            return;
        };
        match repository.status() {
            Some(status) => {
                self.show_commit_box(ui, theme, status, repository.is_busy(), actions);
                self.show_changes(ui, theme, status, actions);
            }
            None if repository.has_loaded() => {
                hint(ui, theme, "This folder is not a Git repository yet.");
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let size = vec2(ui.available_width() - 12.0, 28.0);
                    if primary_button(ui, theme, "Initialize Repository", size).clicked() {
                        actions.push(Action::Run(Command::GitInitialize));
                    }
                });
            }
            None => hint(ui, theme, "Loading…"),
        }
    }

    fn show_commit_box(&mut self, ui: &mut Ui, theme: &ColorTheme, status: &GitStatus, is_busy: bool, actions: &mut Vec<Action>) {
        let id = Id::unique("commit-message");
        let is_focused = ui.memory(|memory| memory.has_focus(id));
        let submitted = is_focused && ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Enter));
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.vertical(|ui| {
                let width = ui.available_width() - 10.0;
                let branch = status.branch.as_deref().unwrap_or("this branch");
                let hint = format!("Message (Ctrl+Enter to commit on \"{branch}\")");
                style::input_frame(theme, is_focused).show(ui, |ui| {
                    TextEdit::multiline(&mut self.message)
                        .id(id)
                        .hint_text(RichText::new(hint).color(theme.color("input.placeholderForeground")))
                        .frame(eframe::egui::Frame::NONE)
                        .desired_rows(1)
                        .desired_width(width - 14.0)
                        .show(ui);
                });
                ui.add_space(2.0);
                let stages_all = status.staged.is_empty();
                let label = if stages_all { "Commit All" } else { "Commit" };
                let can_commit = !self.message.trim().is_empty() && status.change_count() > 0 && !is_busy;
                let clicked = ui
                    .add_enabled_ui(can_commit, |ui| primary_button(ui, theme, label, vec2(width, 28.0)).clicked())
                    .inner;
                if can_commit && (clicked || submitted) {
                    actions.push(Action::Git(GitOperation::Commit {
                        message: self.message.trim().to_owned(),
                        stages_all,
                    }));
                }
            });
        });
        ui.add_space(6.0);
    }

    fn show_changes(&mut self, ui: &mut Ui, theme: &ColorTheme, status: &GitStatus, actions: &mut Vec<Action>) {
        if status.change_count() == 0 {
            hint(ui, theme, "No changes since the last commit.");
            return;
        }
        let mut rows: Vec<(Section, Option<&FileChange>)> = Vec::new();
        for (section, changes, is_collapsed) in [
            (Section::Staged, &status.staged, self.is_staged_collapsed),
            (Section::Changes, &status.unstaged, self.is_changes_collapsed),
        ] {
            if changes.is_empty() {
                continue;
            }
            rows.push((section, None));
            if !is_collapsed {
                rows.extend(changes.iter().map(|change| (section, Some(change))));
            }
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .id_salt("source-control-rows")
            .auto_shrink(false)
            .show_rows(ui, style::LIST_ROW_HEIGHT, rows.len(), |ui, visible| {
                for (section, change) in &rows[visible] {
                    match change {
                        Some(change) => self.show_change(ui, theme, *section, change, actions),
                        None => self.show_section(ui, theme, *section, status, actions),
                    }
                }
            });
    }

    fn show_section(&mut self, ui: &mut Ui, theme: &ColorTheme, section: Section, status: &GitStatus, actions: &mut Vec<Action>) {
        let (title, changes, is_collapsed) = match section {
            Section::Staged => ("Staged Changes", &status.staged, &mut self.is_staged_collapsed),
            Section::Changes => ("Changes", &status.unstaged, &mut self.is_changes_collapsed),
        };
        let row = ListRow::new(title, theme.color("sideBarSectionHeader.foreground"))
            .arrow(!*is_collapsed)
            .badge(changes.len().to_string(), theme.color("badge.foreground"))
            .actions(if section == Section::Changes { 2 } else { 1 })
            .show(ui, theme);
        if row.response.contains_pointer() {
            let paths = || changes.iter().map(|change| change.path.clone()).collect();
            let mut buttons = row_buttons(ui, row.actions_rect);
            match section {
                Section::Staged => {
                    if icon_button(&mut buttons, theme, icons::REMOVE, "Unstage All Changes").clicked() {
                        actions.push(Action::Git(GitOperation::Unstage(paths())));
                    }
                }
                Section::Changes => {
                    if icon_button(&mut buttons, theme, icons::DISCARD, "Discard All Changes").clicked() {
                        actions.push(Action::AskToDiscard(changes.clone()));
                    }
                    if icon_button(&mut buttons, theme, icons::ADD, "Stage All Changes").clicked() {
                        actions.push(Action::Git(GitOperation::Stage(paths())));
                    }
                }
            }
        }
        if row.response.clicked() {
            *is_collapsed = !*is_collapsed;
        }
    }

    fn show_change(&mut self, ui: &mut Ui, theme: &ColorTheme, section: Section, change: &FileChange, actions: &mut Vec<Action>) {
        let (folder, name) = change.path.rsplit_once('/').unwrap_or(("", &change.path));
        let color = change_color(change.kind, theme);
        let mut name = highlight_deleted(name, change.kind, color);
        name.wrap.max_rows = 1;
        let key = (section == Section::Staged, change.path.clone());
        let label = change.path.clone();
        let row = ListRow::from_job(name, label)
            .depth(1)
            .file_icon(icons::file_icon(&change.path, theme))
            .detail(folder)
            .badge(change.kind.letter(), color)
            .selected(self.selected.as_ref() == Some(&key))
            .actions(if section == Section::Changes { 3 } else { 2 })
            .show(ui, theme);
        if row.response.contains_pointer() {
            let mut buttons = row_buttons(ui, row.actions_rect);
            let paths = vec![change.path.clone()];
            if change.kind != ChangeKind::Deleted
                && icon_button(&mut buttons, theme, icons::GO_TO_FILE, "Open File").clicked()
            {
                actions.push(Action::OpenFile {
                    path: change.path.clone().into(),
                    location: None,
                    is_preview: true,
                });
            }
            match section {
                Section::Staged => {
                    if icon_button(&mut buttons, theme, icons::REMOVE, "Unstage Changes").clicked() {
                        actions.push(Action::Git(GitOperation::Unstage(paths)));
                    }
                }
                Section::Changes => {
                    if icon_button(&mut buttons, theme, icons::DISCARD, "Discard Changes").clicked() {
                        actions.push(Action::AskToDiscard(vec![change.clone()]));
                    }
                    if icon_button(&mut buttons, theme, icons::ADD, "Stage Changes").clicked() {
                        actions.push(Action::Git(GitOperation::Stage(paths)));
                    }
                }
            }
        }
        if row.response.clicked() {
            self.selected = Some(key);
            actions.push(Action::OpenDiff(change.path.clone().into()));
        }
    }
}

fn highlight_deleted(name: &str, kind: ChangeKind, color: eframe::egui::Color32) -> eframe::egui::text::LayoutJob {
    let mut job = eframe::egui::text::LayoutJob::simple_singleline(name.to_owned(), fonts::interface(13.0), color);
    if kind == ChangeKind::Deleted {
        job.sections[0].format.strikethrough = eframe::egui::Stroke::new(1.0, color);
    }
    job
}

fn row_buttons(ui: &mut Ui, rect: eframe::egui::Rect) -> Ui {
    let mut buttons = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    buttons.spacing_mut().item_spacing.x = 0.0;
    buttons
}

fn hint(ui: &mut Ui, theme: &ColorTheme, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - 12.0);
            ui.label(RichText::new(text).color(theme.color("descriptionForeground")));
        });
    });
    ui.add_space(8.0);
}
