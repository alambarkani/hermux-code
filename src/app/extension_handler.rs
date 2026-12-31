use std::path::Path;
use std::sync::Arc;

use super::HermuxApp;
use super::action::Action;
use crate::extensions::background_program::BackgroundPrograms;
use crate::extensions::load_extensions;
use crate::extensions::marketplace::MarketplaceEvent;
use crate::language::LanguageServers;
use crate::language::lsp::LspServer;
use crate::ui::dialog::{Dialog, DialogChoice};

impl HermuxApp {
    pub(super) fn load_extensions(&mut self) {
        self.extensions = load_extensions(&self.config.extensions_folder());
        for broken in &self.extensions.broken {
            let name = broken.folder_name();
            self.notifications.error(format!("The extension {name} could not be loaded: {}", broken.error));
        }
        self.start_language_servers();
        self.start_background_programs();
    }

    fn start_background_programs(&mut self) {
        let programs = self.extensions.extensions.iter().flat_map(|extension| &extension.background_programs);
        let context = self.context.clone();
        self.background_programs = BackgroundPrograms::start(programs.cloned().collect(), move || context.request_repaint());
    }

    pub(super) fn reload_extensions(&mut self) {
        self.marketplace.reload();
        self.load_extensions();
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

    pub(super) fn ask_to_install_extension(&mut self, id: &str) {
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
        self.language_servers = LanguageServers::default();
        self.document_sync.reset();
        self.symbol_rename = None;
    }

    /// Replaces all servers, because each of them works on one folder. Their programs only run
    /// once a file of their language is open.
    pub(super) fn start_language_servers(&mut self) {
        let root = self.root().map(Path::to_path_buf);
        let mut servers = LanguageServers::default();
        for config in self.extensions.extensions.iter().flat_map(|extension| &extension.language_servers) {
            servers.register(Arc::new(LspServer::new(config.clone(), root.clone())));
        }
        self.stop_language_servers();
        self.language_servers = servers;
    }
}
