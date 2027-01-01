use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use super::HermuxApp;
use super::action::Action;
use super::code_assist::CodeAssist;
use super::language_reports::LanguageReports;
use crate::extensions::background_program::BackgroundPrograms;
use crate::extensions::{has_extension, load_extensions};
use crate::extensions::marketplace::MarketplaceEvent;
use crate::language::LanguageServers;
use crate::language::lsp::{LspServer, Workspace};
use crate::ui::dialog::{Dialog, DialogChoice};
use crate::ui::extension_page::ExtensionSection;
use crate::workspace::companion_files::{Companion, companions_of};
use crate::workspace::hidden_files::HiddenFiles;

impl HermuxApp {
    pub(super) fn load_extensions(&mut self) {
        self.extensions = load_extensions(&self.config.extensions_folder());
        for broken in &self.extensions.broken {
            let name = broken.folder_name();
            self.notifications.error(format!("The extension {name} could not be loaded: {}", broken.error));
        }
        let (settings, settings_error) = self.config.load_extension_settings();
        self.extension_settings = settings;
        if let Some(error) = settings_error {
            self.notifications.error(error);
        }
        for page in self.groups.extension_pages() {
            page.forget_documents();
        }
        self.start_language_servers();
        self.start_background_programs();
        self.update_hidden_files();
    }

    pub(super) fn hidden_files(&self, folder: &Path) -> HiddenFiles {
        if self.settings.show_hidden_files {
            return HiddenFiles::default();
        }
        let rules = self.extensions.extensions.iter().flat_map(|extension| &extension.hidden_files);
        HiddenFiles::in_folder(folder, rules)
    }

    /// The files that have to be renamed and deleted together with this one.
    pub(super) fn companions_of(&self, path: &Path) -> Vec<Companion> {
        let Some(folder) = &self.folder else {
            return Vec::new();
        };
        let rules = self.extensions.extensions.iter().flat_map(|extension| &extension.companion_files);
        companions_of(path, &folder.root, rules)
    }

    pub(super) fn update_hidden_files(&mut self) {
        let Some(root) = self.folder.as_ref().map(|folder| folder.root.clone()) else {
            return;
        };
        let hidden = self.hidden_files(&root);
        self.search.hidden_patterns = hidden.patterns().to_owned();
        if let Some(folder) = &mut self.folder {
            folder.hide(hidden, &self.context);
        }
    }

    fn start_background_programs(&mut self) {
        let programs = self.extensions.extensions.iter().flat_map(|extension| extension.configured_programs(&self.extension_settings));
        let context = self.context.clone();
        self.background_programs = BackgroundPrograms::start(programs.collect(), move || context.request_repaint());
    }

    pub(super) fn reload_extensions(&mut self) {
        self.marketplace.reload();
        self.load_extensions();
        for extension in &self.extensions.extensions {
            if !extension.notes.is_empty() {
                let notes = extension.notes.join(" ");
                self.notifications.info(format!("Parts of the extension {} were ignored. {notes}", extension.name));
            }
        }
        let names: Vec<&str> = self.extensions.extensions.iter().map(|extension| extension.name.as_str()).collect();
        let message = if self.extensions.is_empty() {
            format!("There are no extensions in {}.", self.config.extensions_folder().display())
        } else if names.is_empty() {
            return;
        } else {
            format!("Loaded extensions: {}.", names.join(", "))
        };
        self.notifications.info(message);
    }

    pub(super) fn open_extensions_folder(&mut self) {
        let folder = self.config.extensions_folder();
        match std::fs::create_dir_all(&folder) {
            Ok(()) => self.actions.push(Action::RevealInFileManager(folder)),
            Err(error) => self
                .notifications
                .error(format!("The extensions folder could not be created: {error}")),
        }
    }

    pub(super) fn poll_marketplace(&mut self) {
        for event in self.marketplace.poll() {
            // Even after a failure, because the programs may have been stopped for the change.
            self.load_extensions();
            match event {
                MarketplaceEvent::Installed { name, version } => {
                    self.notifications.info(format!("Installed {name} {version}."));
                }
                MarketplaceEvent::Removed { name } => self.notifications.info(format!("Uninstalled {name}.")),
                MarketplaceEvent::Failed(error) => self.notifications.error(error),
            }
        }
    }

    pub(super) fn open_extension(&mut self, id: &str, section: ExtensionSection) {
        self.notice_extension_installed_elsewhere(id);
        let installed = self.extensions.find(id).map(|extension| &extension.name);
        let Some(name) = installed.or_else(|| self.marketplace.find(id).map(|listed| &listed.name)).cloned() else {
            return;
        };
        if let Some(released) = self.groups.show_extension(id, &name, section) {
            self.release_buffer(released);
        }
    }

    pub(super) fn change_extension_setting(&mut self, id: &str, key: &str, value: Value) {
        let settings = self.extensions.find(id).map(|extension| &extension.settings);
        if let Some(definition) = settings.and_then(|settings| settings.iter().find(|setting| setting.key == key)) {
            self.extension_settings.set(id, definition, value);
            self.apply_extension_settings(id);
        }
    }

    pub(super) fn reset_extension_settings(&mut self, id: &str) {
        self.extension_settings.reset(id);
        self.apply_extension_settings(id);
    }

    /// Programs only receive their settings when they start.
    fn apply_extension_settings(&mut self, id: &str) {
        if let Err(error) = self.config.save_extension_settings(&self.extension_settings) {
            self.notifications.error(format!("The settings of extensions could not be saved: {error}"));
        }
        let Some(extension) = self.extensions.find(id) else {
            return;
        };
        let (has_servers, has_programs) =
            (!extension.language_servers.is_empty(), !extension.background_programs.is_empty());
        if has_servers {
            self.start_language_servers();
        }
        if has_programs {
            self.start_background_programs();
        }
    }

    /// Another window or the user may have added the extension since the folder was read.
    /// Returns whether that was the case.
    fn notice_extension_installed_elsewhere(&mut self, id: &str) -> bool {
        let is_new = !self.extensions.contains(id) && has_extension(&self.config.extensions_folder(), id);
        if is_new {
            self.load_extensions();
        }
        is_new
    }

    pub(super) fn ask_to_install_extension(&mut self, id: &str) {
        if self.notice_extension_installed_elsewhere(id) {
            self.notifications.info("This extension is already installed.");
            return;
        }
        let Some(extension) = self.marketplace.find(id) else {
            return;
        };
        self.dialog = Some(Dialog {
            title: format!("Install {} {}?", extension.name, extension.version),
            detail: format!(
                "{} Extensions can start programs with your permissions, so only install ones that you trust.",
                extension.description
            ),
            choices: vec![
                DialogChoice::new("Install", Action::InstallExtension(id.to_owned())),
                DialogChoice::cancel(),
            ],
        });
    }

    pub(super) fn install_extension(&mut self, id: &str) {
        if self.marketplace.is_changing_extensions() {
            return;
        }
        let Some(extension) = self.marketplace.find(id).cloned() else {
            return;
        };
        if self.extensions.contains(id) {
            self.stop_extension_programs();
        }
        self.marketplace.install(extension);
    }

    pub(super) fn uninstall_extension(&mut self, id: &str) {
        if self.marketplace.is_changing_extensions() {
            return;
        }
        if let Some(extension) = self.extensions.find(id).cloned() {
            self.stop_extension_programs();
            self.marketplace.remove(&extension);
        }
    }

    /// Running programs keep the folder of their extension from being replaced.
    fn stop_extension_programs(&mut self) {
        self.stop_language_servers();
        self.background_programs = BackgroundPrograms::default();
    }

    fn stop_language_servers(&mut self) {
        self.finish_waiting_saves();
        self.formatting.clear();
        self.references.give_up();
        self.language_servers = LanguageServers::default();
        self.document_sync.reset();
        self.language_reports = None;
        self.problems.clear();
        self.server_activities.clear();
        self.buffers.clear_tokens();
        self.symbol_rename = None;
        self.code_assist = CodeAssist::default();
    }

    /// Replaces all servers, because each of them works on one folder. Their programs only run
    /// once a file of their language is open.
    pub(super) fn start_language_servers(&mut self) {
        let workspace = || Workspace {
            root: self.root().map(Path::to_path_buf),
            fallback_encoding: self.settings.fallback_encoding,
        };
        let mut servers = LanguageServers::default();
        for config in self.extensions.extensions.iter().flat_map(|extension| extension.configured_servers(&self.extension_settings)) {
            let is_supplement = config.is_supplement;
            let server = Arc::new(LspServer::new(config, workspace()));
            if is_supplement {
                servers.register_supplement(server);
            } else {
                servers.register(server);
            }
        }
        let (receivers, reports) = LanguageReports::new(&self.context);
        servers.send_tokens_to(&receivers.tokens);
        servers.send_problems_to(&receivers.problems);
        servers.propose_edits_to(&receivers.edits);
        servers.report_activities_to(&receivers.activities);
        self.stop_language_servers();
        self.language_reports = Some(reports);
        self.language_servers = servers;
    }
}
