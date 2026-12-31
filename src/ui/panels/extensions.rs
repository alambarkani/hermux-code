use std::path::Path;

use eframe::egui::{ScrollArea, Ui};

use super::{header, hint, row_buttons};
use crate::app::action::Action;
use crate::app::command::Command;
use crate::extensions::marketplace::{ListedExtension, Marketplace};
use crate::extensions::{BrokenExtension, Extension, LoadedExtensions};
use crate::theme::ColorTheme;
use crate::ui::extension_page::ExtensionSection;
use crate::ui::icons;
use crate::ui::widgets::{ListRow, icon_button};

/// Lists the installed extensions and those of the marketplace.
#[derive(Default)]
pub struct ExtensionsPanel {
    is_installed_collapsed: bool,
    is_marketplace_collapsed: bool,
}

impl ExtensionsPanel {
    /// `shown` is the extension that the active tab is about.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        installed: &LoadedExtensions,
        marketplace: &Marketplace,
        shown: Option<&str>,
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
                self.show_installed(ui, theme, installed, marketplace, shown, actions);
                self.show_marketplace(ui, theme, installed, marketplace, shown, actions);
            });
    }

    fn show_installed(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        installed: &LoadedExtensions,
        marketplace: &Marketplace,
        shown: Option<&str>,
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
            let is_shown = shown == Some(extension.folder_name().as_str());
            show_extension(ui, theme, extension, marketplace.update_for(extension), is_shown, actions);
        }
    }

    fn show_marketplace(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        installed: &LoadedExtensions,
        marketplace: &Marketplace,
        shown: Option<&str>,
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
            show_available(ui, theme, extension, shown == Some(extension.id.as_str()), actions);
        }
    }
}

fn show_extension(
    ui: &mut Ui,
    theme: &ColorTheme,
    extension: &Extension,
    update: Option<&ListedExtension>,
    is_shown: bool,
    actions: &mut Vec<Action>,
) {
    let id = extension.folder_name();
    let detail = match update {
        Some(update) => format!("Update to {} available", update.version),
        None => extension.description.clone(),
    };
    let has_settings = !extension.settings.is_empty();
    let row = ListRow::new(&extension.name, theme.color("sideBar.foreground"))
        .icon(icons::EXTENSIONS, theme.color("icon.foreground"))
        .detail(&detail)
        .depth(1)
        .selected(is_shown)
        .actions(3 + usize::from(update.is_some()) + usize::from(has_settings))
        .show(ui, theme);
    if row.response.contains_pointer() {
        let mut buttons = row_buttons(ui, row.actions_rect);
        if let Some(update) = update {
            let label = format!("Update to {}", update.version);
            if icon_button(&mut buttons, theme, icons::CLOUD_DOWNLOAD, &label).clicked() {
                actions.push(Action::InstallExtension(update.id.clone()));
            }
        }
        if has_settings && icon_button(&mut buttons, theme, icons::SETTINGS, "Extension Settings").clicked() {
            actions.push(Action::OpenExtension { id: id.clone(), section: ExtensionSection::Settings });
        }
        if icon_button(&mut buttons, theme, icons::GO_TO_FILE, "Open Manifest").clicked() {
            actions.push(open_manifest(&extension.manifest_path));
        }
        if icon_button(&mut buttons, theme, icons::FOLDER_OPENED, "Reveal in File Explorer").clicked() {
            actions.push(Action::RevealInFileManager(extension.manifest_path.clone()));
        }
        if icon_button(&mut buttons, theme, icons::TRASH, "Uninstall").clicked() {
            actions.push(Action::UninstallExtension(id.clone()));
        }
    }
    if row.response.clicked() {
        actions.push(Action::OpenExtension { id, section: ExtensionSection::Details });
    }
    if !extension.description.is_empty() {
        row.response.on_hover_text(&extension.description);
    }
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

fn show_available(ui: &mut Ui, theme: &ColorTheme, extension: &ListedExtension, is_shown: bool, actions: &mut Vec<Action>) {
    let obstacle = extension.obstacle();
    let row = ListRow::new(&extension.name, theme.color("sideBar.foreground"))
        .depth(1)
        .icon(icons::EXTENSIONS, theme.color("icon.foreground"))
        .detail(obstacle.as_ref().unwrap_or(&extension.description))
        .actions(usize::from(obstacle.is_none()))
        .selected(is_shown)
        .show(ui, theme);
    if obstacle.is_none() && row.response.contains_pointer() {
        let mut buttons = row_buttons(ui, row.actions_rect);
        if icon_button(&mut buttons, theme, icons::CLOUD_DOWNLOAD, "Install").clicked() {
            actions.push(Action::AskToInstallExtension(extension.id.clone()));
        }
    }
    if row.response.clicked() {
        actions.push(Action::OpenExtension { id: extension.id.clone(), section: ExtensionSection::Details });
    }
    row.response.on_hover_text(format!("{} {}\n{}", extension.name, extension.version, extension.description));
}

/// Returns whether the section is expanded.
fn show_section_title(ui: &mut Ui, theme: &ColorTheme, title: &str, count: usize, is_collapsed: &mut bool) -> bool {
    let row = ListRow::new(title, theme.color("sideBarSectionHeader.foreground"))
        .arrow(!*is_collapsed)
        .badge(count.to_string(), theme.color("descriptionForeground"))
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
