//! The connection to language servers. The editor has none itself: extensions bring them.

pub mod lsp;
pub mod rename;
pub mod tokens;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ropey::Rope;

use rename::{RenameReply, RenameRequest};
use tokens::TokenReceiver;

/// The text of an open file, which may have unsaved changes.
#[derive(Clone, Debug)]
pub struct OpenDocument {
    pub path: PathBuf,
    /// As in the language picker, for example `Rust`.
    pub language: String,
    pub text: Rope,
}

/// Understands the code of one or more languages. Methods must not block: answers go to the
/// reply, from any thread.
pub trait LanguageServer: Send + Sync {
    /// Takes names as in the language picker, for example `Rust`.
    fn supports(&self, language: &str) -> bool;

    /// Receives all open documents that the server is responsible for, whenever one has changed.
    fn update_documents(&self, documents: Vec<OpenDocument>);

    /// Tells about files that were written, created or deleted on disk.
    fn files_changed(&self, paths: &[PathBuf]);

    /// Always follows an update with the current documents.
    fn rename(&self, request: RenameRequest, reply: RenameReply);

    /// Servers that can tell what the words in the open documents are do so from now on, for all
    /// of them and again after every change.
    fn send_tokens_to(&self, _receiver: TokenReceiver) {}
}

#[derive(Default)]
pub struct LanguageServers {
    servers: Vec<Arc<dyn LanguageServer>>,
}

impl LanguageServers {
    pub fn register(&mut self, server: Arc<dyn LanguageServer>) {
        self.servers.push(server);
    }

    /// If several servers support a language, the one registered first is responsible.
    pub fn for_language(&self, language: &str) -> Option<Arc<dyn LanguageServer>> {
        self.servers.iter().find(|server| server.supports(language)).cloned()
    }

    pub fn update_documents(&self, documents: &[OpenDocument]) {
        let mut groups: Vec<Vec<OpenDocument>> = vec![Vec::new(); self.servers.len()];
        for document in documents {
            let responsible = self.servers.iter().position(|server| server.supports(&document.language));
            if let Some(index) = responsible {
                groups[index].push(document.clone());
            }
        }
        for (server, documents) in self.servers.iter().zip(groups) {
            server.update_documents(documents);
        }
    }

    pub fn send_tokens_to(&self, receiver: &TokenReceiver) {
        for server in &self.servers {
            server.send_tokens_to(Arc::clone(receiver));
        }
    }

    pub fn files_changed<'a>(&self, paths: impl IntoIterator<Item = &'a Path>) {
        let paths: Vec<PathBuf> = paths.into_iter().map(Path::to_path_buf).collect();
        for server in &self.servers {
            server.files_changed(&paths);
        }
    }
}
