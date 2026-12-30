use std::collections::HashSet;
use std::path::{Path, PathBuf};

use eframe::egui::{ScrollArea, Ui, vec2};

use super::{header, hint, row_buttons};
use crate::app::action::Action;
use crate::app::command::Command;
use crate::extensions::{BrokenExtension, Extension, LoadedExtensions};
use crate::language::lsp::ServerConfig;
use crate::theme::ColorTheme;
use crate::ui::icons;
use crate::ui::widgets::{ListRow, icon_button, primary_button};

/// Lists the installed extensions with what they add to the editor.
#[derive(Default)]
pub struct ExtensionsPanel {
    collapsed: HashSet<PathBuf>,
}

impl ExtensionsPanel {
    pub fn show(&mut self, ui: &mut Ui, theme: &ColorTheme, installed: &LoadedExtensions, actions: &mut Vec<Action>) {
        header(ui, theme, "Extensions", |ui| {
            for (icon, command) in [
                (icons::REFRESH, Command::ReloadExtensions),
                (icons::FOLDER_OPENED, Command::OpenExtensionsFolder),
            ] {
                if icon_button(ui, theme, icon, command.menu_label()).clicked() {
                    actions.push(Action::Run(command));
                }
            }
        });
        if installed.is_empty() {
            show_empty(ui, theme, actions);
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .id_salt("extension-rows")
            .auto_shrink(false)
            .show(ui, |ui| {
                for broken in &installed.broken {
                    show_broken(ui, theme, broken, actions);
                }
                for extension in &installed.extensions {
                    self.show_extension(ui, theme, extension, actions);
                }
            });
    }

    fn show_extension(&mut self, ui: &mut Ui, theme: &ColorTheme, extension: &Extension, actions: &mut Vec<Action>) {
        let is_expanded = !self.collapsed.contains(&extension.manifest_path);
        let row = ListRow::new(&extension.name, theme.color("sideBar.foreground"))
            .arrow(is_expanded)
            .icon(icons::EXTENSIONS, theme.color("icon.foreground"))
            .detail(&extension.description)
            .actions(2)
            .show(ui, theme);
        if row.response.contains_pointer() {
            let mut buttons = row_buttons(ui, row.actions_rect);
            if icon_button(&mut buttons, theme, icons::GO_TO_FILE, "Open Manifest").clicked() {
                actions.push(open_manifest(&extension.manifest_path));
            }
            if icon_button(&mut buttons, theme, icons::FOLDER_OPENED, "Reveal in File Explorer").clicked() {
                actions.push(Action::RevealInFileManager(extension.manifest_path.clone()));
            }
        }
        if row.response.clicked() {
            if is_expanded {
                self.collapsed.insert(extension.manifest_path.clone());
            } else {
                self.collapsed.remove(&extension.manifest_path);
            }
        }
        if !extension.description.is_empty() {
            row.response.on_hover_text(&extension.description);
        }
        if is_expanded {
            for server in &extension.language_servers {
                show_server(ui, theme, server);
            }
        }
    }
}

fn show_server(ui: &mut Ui, theme: &ColorTheme, server: &ServerConfig) {
    let mut languages: Vec<&str> = server.languages.keys().map(String::as_str).collect();
    languages.sort_unstable();
    let languages = languages.join(", ");
    ListRow::new(&server.command, theme.color("sideBar.foreground"))
        .depth(5)
        .detail(&languages)
        .show(ui, theme)
        .response
        .on_hover_text(format!("Language server for {languages}"));
}

fn show_broken(ui: &mut Ui, theme: &ColorTheme, broken: &BrokenExtension, actions: &mut Vec<Action>) {
    let row = ListRow::new(broken.folder_name(), theme.color("list.warningForeground"))
        .icon(icons::ERROR, theme.color("list.warningForeground"))
        .detail(&broken.error)
        .show(ui, theme);
    if row.response.clicked() {
        actions.push(open_manifest(&broken.manifest_path));
    }
    row.response.on_hover_text(&broken.error);
}

fn show_empty(ui: &mut Ui, theme: &ColorTheme, actions: &mut Vec<Action>) {
    hint(
        ui,
        theme,
        "No extensions are installed. Put them into the extensions folder and reload to connect language servers.",
    );
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        let size = vec2(ui.available_width() - 12.0, 28.0);
        if primary_button(ui, theme, "Open Extensions Folder", size).clicked() {
            actions.push(Action::Run(Command::OpenExtensionsFolder));
        }
    });
}

fn open_manifest(path: &Path) -> Action {
    Action::OpenFile { path: path.to_path_buf(), location: None, is_preview: true }
}
