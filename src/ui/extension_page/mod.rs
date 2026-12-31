//! A tab about one extension, with its documents and its settings.

mod documents_view;
mod settings_view;

use eframe::egui::{RichText, Ui};

use crate::app::action::Action;
use crate::extensions::documents::DocumentSource;
use crate::extensions::marketplace::{ListedExtension, Marketplace};
use crate::extensions::settings::ExtensionSettings;
use crate::extensions::{Extension, LoadedExtensions};
use crate::theme::ColorTheme;
use crate::ui::fonts;
use crate::ui::widgets::{primary_button, show_page};
use documents_view::DocumentsView;
use settings_view::SettingsView;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExtensionSection {
    #[default]
    Details,
    Changelog,
    Settings,
}

impl ExtensionSection {
    const ALL: [Self; 3] = [Self::Details, Self::Changelog, Self::Settings];

    fn label(self) -> &'static str {
        match self {
            Self::Details => "Details",
            Self::Changelog => "Changelog",
            Self::Settings => "Settings",
        }
    }
}

/// What the editor knows about extensions.
pub struct ExtensionContext<'a> {
    pub installed: &'a LoadedExtensions,
    pub marketplace: &'a Marketplace,
    pub settings: &'a ExtensionSettings,
}

pub struct ExtensionPage {
    /// Name of its folder, which is also its id in the marketplace.
    id: String,
    name: String,
    pub section: ExtensionSection,
    documents: DocumentsView,
    settings: SettingsView,
}

impl ExtensionPage {
    pub fn new(id: String, name: String, section: ExtensionSection) -> Self {
        Self { id, name, section, documents: DocumentsView::default(), settings: SettingsView::default() }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Reads the documents again when they are needed next.
    pub fn forget_documents(&mut self) {
        self.documents = DocumentsView::default();
    }

    pub fn show(&mut self, ui: &mut Ui, theme: &ColorTheme, context: &ExtensionContext, actions: &mut Vec<Action>) {
        let installed = context.installed.find(&self.id);
        let listed = context.marketplace.find(&self.id);
        show_page(ui, theme, &format!("extension-{}", self.id), |ui| {
            let Some(description) = Description::of(installed, listed) else {
                ui.label(format!("{} is no longer installed, and the marketplace does not offer it.", self.name));
                return;
            };
            description.show(ui, theme);
            ui.add_space(10.0);
            show_buttons(ui, theme, installed, listed, context.marketplace, actions);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.visuals_mut().selection.bg_fill = theme.color("list.activeSelectionBackground");
                for section in ExtensionSection::ALL {
                    ui.selectable_value(&mut self.section, section, section.label());
                }
            });
            ui.separator();
            ui.add_space(10.0);
            match self.section {
                ExtensionSection::Settings => self.settings.show(ui, theme, installed, context.settings, actions),
                section => {
                    if section == ExtensionSection::Details
                        && let Some(extension) = installed
                    {
                        show_additions(ui, theme, extension);
                    }
                    if let Some(source) = document_source(installed, listed, context.marketplace) {
                        self.documents.show(ui, theme, source, section);
                    }
                }
            }
        });
    }
}

/// An update is described by the documents that come with it, which tell what is new.
fn document_source(
    installed: Option<&Extension>,
    listed: Option<&ListedExtension>,
    marketplace: &Marketplace,
) -> Option<DocumentSource> {
    match installed {
        Some(extension) => Some(match marketplace.update_for(extension) {
            Some(update) => marketplace.documents_of(update),
            None => DocumentSource::Folder(extension.folder().to_path_buf()),
        }),
        None => listed.map(|extension| marketplace.documents_of(extension)),
    }
}

struct Description<'a> {
    name: &'a str,
    text: &'a str,
    state: String,
}

impl<'a> Description<'a> {
    fn of(installed: Option<&'a Extension>, listed: Option<&'a ListedExtension>) -> Option<Self> {
        if let Some(extension) = installed {
            let version = extension.version.as_ref().map_or_else(String::new, |version| format!("{version} · "));
            let state = if extension.is_linked { "Installed as a link to another folder" } else { "Installed" };
            return Some(Self {
                name: &extension.name,
                text: &extension.description,
                state: format!("{version}{state}"),
            });
        }
        let extension = listed?;
        Some(Self {
            name: &extension.name,
            text: &extension.description,
            state: format!("{} · Not installed", extension.version),
        })
    }

    fn show(&self, ui: &mut Ui, theme: &ColorTheme) {
        let quiet = theme.color("descriptionForeground");
        ui.label(RichText::new(self.name).font(fonts::semibold(22.0)));
        ui.label(RichText::new(&self.state).font(fonts::interface(12.0)).color(quiet));
        if !self.text.is_empty() {
            ui.add_space(4.0);
            ui.label(self.text);
        }
    }
}

fn show_buttons(
    ui: &mut Ui,
    theme: &ColorTheme,
    installed: Option<&Extension>,
    listed: Option<&ListedExtension>,
    marketplace: &Marketplace,
    actions: &mut Vec<Action>,
) {
    let size = eframe::egui::vec2(0.0, 26.0);
    ui.horizontal(|ui| {
        ui.add_enabled_ui(!marketplace.is_changing_extensions(), |ui| match (installed, listed) {
            (Some(extension), _) => {
                if let Some(update) = marketplace.update_for(extension)
                    && primary_button(ui, theme, &format!("Update to {}", update.version), size).clicked()
                {
                    actions.push(Action::InstallExtension(update.id.clone()));
                }
                if ui.button("Uninstall").clicked() {
                    actions.push(Action::UninstallExtension(extension.folder_name()));
                }
                if let Some(update) = marketplace.unusable_update_for(extension) {
                    ui.label(format!("Version {} is available. {}", update.version, update.obstacle().unwrap_or_default()));
                }
            }
            (None, Some(extension)) => {
                if let Some(obstacle) = extension.obstacle() {
                    ui.label(obstacle);
                    return;
                }
                if primary_button(ui, theme, "Install", size).clicked() {
                    actions.push(Action::AskToInstallExtension(extension.id.clone()));
                }
            }
            (None, None) => {}
        });
        if marketplace.is_changing_extensions() {
            ui.label("Changing extensions…");
        }
    });
}

/// Says what the extension does in the editor, whatever its documents say.
fn show_additions(ui: &mut Ui, theme: &ColorTheme, extension: &Extension) {
    let servers = extension.language_servers.iter().map(|server| {
        let mut languages: Vec<&str> = server.languages.keys().map(String::as_str).collect();
        languages.sort_unstable();
        format!("Starts {} as language server for {}", server.command, languages.join(", "))
    });
    let programs = extension
        .background_programs
        .iter()
        .map(|program| format!("Runs {} in the background, which hears which file is active", program.command));
    for addition in servers.chain(programs) {
        ui.label(RichText::new(addition).font(fonts::interface(12.0)).color(theme.color("descriptionForeground")));
    }
    ui.add_space(10.0);
}
