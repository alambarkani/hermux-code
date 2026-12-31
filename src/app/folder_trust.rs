use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::HermuxApp;
use super::action::Action;
use crate::editor::buffer::Buffer;
use crate::language::LanguageServer;
use crate::ui::dialog::{Dialog, DialogChoice};
use crate::workspace::is_same_path;

impl HermuxApp {
    /// What the user has decided about a folder, also in another window.
    pub(super) fn trust_decision(&mut self, folder: &Path) -> Option<bool> {
        let (trust, error) = self.config.load_folder_trust();
        self.folder_trust = trust;
        if let Some(error) = error {
            self.notifications.error(error);
        }
        self.folder_trust.decision(folder)
    }

    pub(super) fn ask_to_trust(&mut self, folder: PathBuf) {
        let name = folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy();
        self.dialog = Some(Dialog {
            title: format!("Do you trust the files in {name}?"),
            detail: format!(
                "{}\n\nLanguage servers and Git can run programs that come with a project, such as build scripts. \
                 Without trust you can read and edit all files, but there are no suggestions, no errors in code \
                 and no source control.",
                folder.display()
            ),
            choices: vec![
                DialogChoice::new("Trust Folder", Action::SetFolderTrust { path: folder.clone(), is_trusted: true }),
                DialogChoice::new("Don't Trust", Action::SetFolderTrust { path: folder, is_trusted: false }),
            ],
        });
    }

    pub(super) fn manage_folder_trust(&mut self) {
        let Some(folder) = &self.folder else {
            self.notifications.info("Open a folder to decide whether you trust it.");
            return;
        };
        let root = folder.root.clone();
        if !folder.is_trusted() {
            self.ask_to_trust(root);
            return;
        }
        self.dialog = Some(Dialog {
            title: format!("You trust the files in {}", self.workspace_name()),
            detail: "If you stop trusting this folder, its language servers stop and Git is turned off.".to_owned(),
            choices: vec![
                DialogChoice::new("Stop Trusting", Action::SetFolderTrust { path: root, is_trusted: false }),
                DialogChoice::cancel(),
            ],
        });
    }

    pub(super) fn set_folder_trust(&mut self, path: &Path, is_trusted: bool) {
        self.trust_decision(path);
        self.folder_trust.decide(path, is_trusted);
        if let Err(error) = self.config.save_folder_trust(&self.folder_trust) {
            self.notifications.error(format!("Your decision could not be saved: {error}"));
        }
        if let Some(folder) = self.folder.as_mut().filter(|folder| is_same_path(&folder.root, path)) {
            folder.set_trusted(is_trusted, &self.context);
            self.start_language_servers();
        }
    }

    pub(super) fn why_no_language_server(&self, buffer: &Buffer) -> String {
        let language = buffer.highlighter.syntax_name();
        if self.language_servers.for_language(language).is_some() {
            "Language servers only work in folders that you trust. Change that in the File menu.".to_owned()
        } else {
            format!("This needs a language server for {language}, which no extension provides.")
        }
    }

    /// The server for a file, unless it could run programs of a project that is not trusted.
    pub(super) fn language_server_for(&self, buffer: &Buffer) -> Option<Arc<dyn LanguageServer>> {
        let server = self.language_servers.for_language(buffer.highlighter.syntax_name())?;
        buffer.document.path().is_none_or(|path| self.may_analyze(path)).then_some(server)
    }

    /// Trust in the open folder extends to files elsewhere, because definitions lead to libraries.
    fn may_analyze(&self, path: &Path) -> bool {
        match (&self.folder, self.folder_trust.decision(path)) {
            (Some(folder), decision) => folder.is_trusted() && decision != Some(false),
            (None, decision) => decision == Some(true),
        }
    }
}
