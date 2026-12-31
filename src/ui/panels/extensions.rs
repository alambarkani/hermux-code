use std::collections::HashSet;
use std::path::{Path, PathBuf};

use eframe::egui::{ScrollArea, Ui};

use super::{header, hint, row_buttons};
use crate::app::action::Action;
use crate::app::command::Command;
use crate::extensions::background_program::ProgramConfig;
use crate::extensions::marketplace::{ListedExtension, Marketplace};
use crate::extensions::{BrokenExtension, Extension, LoadedExtensions};
use crate::language::lsp::ServerConfig;
use crate::theme::ColorTheme;
use crate::ui::icons;
use crate::ui::widgets::{ListRow, icon_button};

/// Lists the installed extensions with what they add to the editor, and those of the marketplace.
#[derive(Default)]
pub struct ExtensionsPanel {
    collapsed: HashSet<PathBuf>,
    is_installed_collapsed: bool,
    is_marketplace_collapsed: bool,
}

impl ExtensionsPanel {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        installed: &LoadedExtensions,
        marketplace: &Marketplace,
        actions: &mut Vec<Action>,
    ) {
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
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .id_salt("extension-rows")
            .auto_shrink(false)
            .show(ui, |ui| {
                self.show_installed(ui, theme, installed, marketplace, actions);
                self.show_marketplace(ui, theme, installed, marketplace, actions);
            });
    }

    fn show_installed(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        installed: &LoadedExtensions,
        marketplace: &Marketplace,
        actions: &mut Vec<Action>,
    ) {
        let count = installed.extensions.len() + installed.broken.len();
        if !show_section_title(ui, theme, "Installed", count, &mut self.is_installed_collapsed) {
            return;
        }
        if installed.is_empty() {
            section_hint(ui, theme, "No extensions are installed.");
        }
        for broken in &installed.broken {
            show_broken(ui, theme, broken, actions);
        }
        for extension in &installed.extensions {
            self.show_extension(ui, theme, extension, marketplace.update_for(extension), actions);
        }
    }

    fn show_marketplace(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        installed: &LoadedExtensions,
        marketplace: &Marketplace,
        actions: &mut Vec<Action>,
    ) {
        let available: Vec<&ListedExtension> = marketplace.not_installed(|id| installed.contains(id)).collect();
        if !show_section_title(ui, theme, "Marketplace", available.len(), &mut self.is_marketplace_collapsed) {
            return;
        }
        if marketplace.is_changing_extensions() {
            section_hint(ui, theme, "Changing extensions…");
        }
        if let Some(error) = marketplace.error() {
            section_hint(ui, theme, &format!("The marketplace could not be loaded: {error}"));
        } else if available.is_empty() {
            let is_loading = marketplace.is_loading();
            section_hint(ui, theme, if is_loading { "Loading…" } else { "There are no further extensions." });
        }
        for extension in available {
            show_available(ui, theme, extension, actions);
        }
    }

    fn show_extension(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        extension: &Extension,
        update: Option<&ListedExtension>,
        actions: &mut Vec<Action>,
    ) {
        let is_expanded = !self.collapsed.contains(&extension.manifest_path);
        let detail = match update {
            Some(update) => format!("Update to {} available", update.version),
            None => extension.description.clone(),
        };
        let row = ListRow::new(&extension.name, theme.color("sideBar.foreground"))
            .arrow(is_expanded)
            .icon(icons::EXTENSIONS, theme.color("icon.foreground"))
            .detail(&detail)
            .depth(1)
            .actions(if update.is_some() { 4 } else { 3 })
            .show(ui, theme);
        if row.response.contains_pointer() {
            let mut buttons = row_buttons(ui, row.actions_rect);
            if let Some(update) = update {
                let label = format!("Update to {}", update.version);
                if icon_button(&mut buttons, theme, icons::CLOUD_DOWNLOAD, &label).clicked() {
                    actions.push(Action::InstallExtension(update.id.clone()));
                }
            }
            if icon_button(&mut buttons, theme, icons::GO_TO_FILE, "Open Manifest").clicked() {
                actions.push(open_manifest(&extension.manifest_path));
            }
            if icon_button(&mut buttons, theme, icons::FOLDER_OPENED, "Reveal in File Explorer").clicked() {
                actions.push(Action::RevealInFileManager(extension.manifest_path.clone()));
            }
            if icon_button(&mut buttons, theme, icons::TRASH, "Uninstall").clicked() {
                actions.push(Action::UninstallExtension(extension.folder_name()));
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
            for program in &extension.background_programs {
                show_program(ui, theme, program);
            }
        }
    }
}

fn show_server(ui: &mut Ui, theme: &ColorTheme, server: &ServerConfig) {
    let mut languages: Vec<&str> = server.languages.keys().map(String::as_str).collect();
    languages.sort_unstable();
    let languages = languages.join(", ");
    ListRow::new(&server.command, theme.color("sideBar.foreground"))
        .depth(6)
        .detail(&languages)
        .show(ui, theme)
        .response
        .on_hover_text(format!("Language server for {languages}"));
}

fn show_program(ui: &mut Ui, theme: &ColorTheme, program: &ProgramConfig) {
    ListRow::new(&program.command, theme.color("sideBar.foreground"))
        .depth(6)
        .detail("Runs in the background")
        .show(ui, theme)
        .response
        .on_hover_text("Runs in the background and hears which file is active");
}

fn show_broken(ui: &mut Ui, theme: &ColorTheme, broken: &BrokenExtension, actions: &mut Vec<Action>) {
    let row = ListRow::new(broken.folder_name(), theme.color("list.warningForeground"))
        .depth(1)
        .icon(icons::ERROR, theme.color("list.warningForeground"))
        .detail(&broken.error)
        .show(ui, theme);
    if row.response.clicked() {
        actions.push(open_manifest(&broken.manifest_path));
    }
    row.response.on_hover_text(&broken.error);
}

fn show_available(ui: &mut Ui, theme: &ColorTheme, extension: &ListedExtension, actions: &mut Vec<Action>) {
    let row = ListRow::new(&extension.name, theme.color("sideBar.foreground"))
        .depth(1)
        .icon(icons::EXTENSIONS, theme.color("icon.foreground"))
        .detail(&extension.description)
        .actions(1)
        .show(ui, theme);
    let mut is_requested = row.response.clicked();
    if row.response.contains_pointer() {
        let mut buttons = row_buttons(ui, row.actions_rect);
        is_requested |= icon_button(&mut buttons, theme, icons::CLOUD_DOWNLOAD, "Install").clicked();
    }
    if is_requested {
        actions.push(Action::AskToInstallExtension(extension.id.clone()));
    }
    row.response.on_hover_text(format!("{} {}\n{}", extension.name, extension.version, extension.description));
}

/// Returns whether the section is expanded.
fn show_section_title(ui: &mut Ui, theme: &ColorTheme, title: &str, count: usize, is_collapsed: &mut bool) -> bool {
    let row = ListRow::new(title, theme.color("sideBarSectionHeader.foreground"))
        .arrow(!*is_collapsed)
        .badge(count.to_string(), theme.color("badge.foreground"))
        .show(ui, theme);
    if row.response.clicked() {
        *is_collapsed = !*is_collapsed;
    }
    !*is_collapsed
}

fn section_hint(ui: &mut Ui, theme: &ColorTheme, text: &str) {
    ui.add_space(4.0);
    hint(ui, theme, text);
}

fn open_manifest(path: &Path) -> Action {
    Action::OpenFile { path: path.to_path_buf(), location: None, is_preview: true }
}
