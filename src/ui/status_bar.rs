use eframe::egui::{Align, Color32, CornerRadius, Layout, Response, Sense, Ui, UiBuilder, WidgetInfo, Role, pos2, vec2};

use super::severity::severity_icon;
use super::widgets::paint_icon;
use super::{fonts, icons};
use crate::app::action::Action;
use crate::app::command::Command;
use crate::editor::buffer::Buffer;
use crate::git::GitRepository;
use crate::language::problems::Severity;
use crate::theme::ColorTheme;
use crate::updater::UpdateState;

pub struct StatusBar<'a> {
    pub theme: &'a ColorTheme,
    pub repository: Option<&'a GitRepository>,
    pub buffer: Option<&'a Buffer>,
    pub update: &'a UpdateState,
    /// In the whole project.
    pub error_count: usize,
    pub warning_count: usize,
    /// What a language server is busy with.
    pub server_activity: Option<&'a str>,
    /// First half of a two-part shortcut that was pressed.
    pub pending_shortcut: Option<String>,
}

impl StatusBar<'_> {
    pub fn show(self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let rect = ui.max_rect().shrink2(vec2(8.0, 0.0));
        let mut left = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        left.spacing_mut().item_spacing.x = 2.0;
        self.show_missing_trust(&mut left, actions);
        self.show_repository(&mut left, actions);
        self.show_problems(&mut left, actions);
        if let Some(activity) = self.server_activity {
            item(&mut left, self.theme, Some(icons::SYNC), activity, "");
        }
        if let Some(pending) = &self.pending_shortcut {
            let text = format!("({pending}) was pressed. Waiting for the second key…");
            item(&mut left, self.theme, None, &text, "");
        }
        let mut right = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)));
        right.spacing_mut().item_spacing.x = 2.0;
        self.show_update(&mut right, actions);
        if let Some(buffer) = self.buffer {
            self.show_buffer(&mut right, buffer, actions);
        }
    }

    fn show_missing_trust(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        if self.repository.is_some_and(GitRepository::is_held_back)
            && item(ui, self.theme, Some(icons::SHIELD), "Folder Not Trusted", "Manage Folder Trust").clicked()
        {
            actions.push(Action::Run(Command::ManageFolderTrust));
        }
    }

    fn show_repository(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Some((repository, status)) = self
            .repository
            .and_then(|repository| Some((repository, repository.status()?)))
        else {
            return;
        };
        let marker = if status.change_count() > 0 { "*" } else { "" };
        let branch = format!("{}{marker}", status.branch.as_deref().unwrap_or("No branch"));
        if item(ui, self.theme, Some(icons::GIT_BRANCH), &branch, "Switch Branch").clicked() {
            actions.push(Action::Run(Command::GitSwitchBranch));
        }
        if repository.is_busy() {
            item(ui, self.theme, Some(icons::SYNC), "Running Git…", "");
        } else if status.upstream.is_some() {
            let counts = format!("{}↓ {}↑", status.behind, status.ahead);
            let (hint, command) = if status.behind > 0 {
                ("Pull", Command::GitPull)
            } else if status.ahead > 0 {
                ("Push", Command::GitPush)
            } else {
                ("Fetch", Command::GitFetch)
            };
            if item(ui, self.theme, Some(icons::SYNC), &counts, hint).clicked() {
                actions.push(Action::Run(command));
            }
        }
    }

    fn show_problems(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        for (severity, count, name) in
            [(Severity::Error, self.error_count, "Errors"), (Severity::Warning, self.warning_count, "Warnings")]
        {
            let icon = Some(severity_icon(severity));
            if count > 0 && item(ui, self.theme, icon, &count.to_string(), name).clicked() {
                actions.push(Action::Run(Command::ShowProblems));
            }
        }
    }

    fn show_update(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let (label, tooltip, action) = match self.update {
            UpdateState::Idle | UpdateState::Checking => return,
            UpdateState::Downloading { progress, .. } => {
                let label = format!("Downloading Update… {:.0}%", progress * 100.0);
                item(ui, self.theme, Some(icons::SYNC), &label, "");
                return;
            }
            UpdateState::Available(release) => (
                format!("Update to {}", release.version),
                "Download and Install the Update",
                Action::InstallUpdate,
            ),
            UpdateState::Installed(version) => {
                (format!("Restart to Use {version}"), "Restart HermuxCode", Action::Restart)
            }
        };
        if item(ui, self.theme, Some(icons::ARROW_UP), &label, tooltip).clicked() {
            actions.push(action);
        }
    }

    fn show_buffer(&self, ui: &mut Ui, buffer: &Buffer, actions: &mut Vec<Action>) {
        let theme = self.theme;
        let document = &buffer.document;
        if item(ui, theme, None, buffer.highlighter.syntax_name(), "Change Language Mode").clicked() {
            actions.push(Action::Run(Command::ChangeLanguage));
        }
        let ending = document.format.line_ending.label();
        if item(ui, theme, None, ending, "Switch Between LF and CRLF").clicked() {
            actions.push(Action::ToggleLineEnding);
        }
        if item(ui, theme, None, document.format.encoding_label(), "Change File Encoding").clicked() {
            actions.push(Action::Run(Command::ChangeEncoding));
        }
        let indentation = buffer.indentation;
        let name = if indentation.uses_spaces { "Spaces" } else { "Tab Size" };
        let response = item(ui, theme, None, &format!("{name}: {}", indentation.width), "Change Indentation");
        eframe::egui::Popup::menu(&response).show(|ui| {
            for (label, uses_spaces) in [("Spaces", true), ("Tabs", false)] {
                for width in [2, 4, 8] {
                    let is_current = indentation.uses_spaces == uses_spaces && indentation.width == width;
                    if ui.selectable_label(is_current, format!("{label}: {width}")).clicked() {
                        actions.push(Action::SetIndentation { uses_spaces, width });
                        ui.close();
                    }
                }
            }
        });
        let primary = document.primary();
        let (line, column) = document.line_and_column(primary.head);
        let mut position = format!("Ln {}, Col {}", line + 1, column + 1);
        if document.selections().len() > 1 {
            position = format!("{} selections", document.selections().len());
        } else if !primary.is_caret() {
            position.push_str(&format!(" ({} selected)", primary.range().len()));
        }
        if item(ui, theme, None, &position, "Go to Line").clicked() {
            actions.push(Action::Run(Command::GoToLine));
        }
    }
}

fn item(ui: &mut Ui, theme: &ColorTheme, icon: Option<char>, text: &str, tooltip: &str) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), fonts::interface(12.0), Color32::PLACEHOLDER);
    let icon_width = if icon.is_some() { 18.0 } else { 0.0 };
    let size = vec2(galley.size().x + icon_width + 12.0, 22.0);
    let sense = if tooltip.is_empty() { Sense::hover() } else { Sense::click() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
    let is_hovered = response.hovered() && !tooltip.is_empty();
    if is_hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), theme.color("statusBarItem.hoverBackground"));
    }
    let color = if is_hovered {
        theme.color("statusBarItem.hoverForeground")
    } else {
        theme.color("statusBar.foreground")
    };
    let middle = rect.center().y;
    if let Some(icon) = icon {
        paint_icon(ui.painter(), pos2(rect.left() + 13.0, middle), icon, 14.0, color);
    }
    let position = pos2(rect.left() + 6.0 + icon_width, middle - galley.size().y / 2.0);
    ui.painter().galley(position, galley, color);
    if tooltip.is_empty() { response } else { response.on_hover_text(tooltip) }
}
