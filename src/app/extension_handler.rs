use std::path::Path;
use std::sync::Arc;

use super::HermuxApp;
use super::action::Action;
use crate::extensions::load_extensions;
use crate::language::LanguageServers;
use crate::language::lsp::LspServer;

impl HermuxApp {
    pub(super) fn load_extensions(&mut self) {
        self.extensions = load_extensions(&self.config.extensions_folder());
        for broken in &self.extensions.broken {
            let name = broken.folder_name();
            self.notifications.error(format!("The extension {name} could not be loaded: {}", broken.error));
        }
        self.start_language_servers();
    }

    pub(super) fn reload_extensions(&mut self) {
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

    /// Replaces all servers, because each of them works on one folder. Their programs only run
    /// once a file of their language is open.
    pub(super) fn start_language_servers(&mut self) {
        let root = self.root().map(Path::to_path_buf);
        let mut servers = LanguageServers::default();
        for config in self.extensions.extensions.iter().flat_map(|extension| &extension.language_servers) {
            servers.register(Arc::new(LspServer::new(config.clone(), root.clone())));
        }
        self.language_servers = servers;
        self.document_sync.reset();
        self.symbol_rename = None;
    }
}
