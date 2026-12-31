//! Talks to language servers that run as programs of their own, in the Language Server Protocol.

mod documents;
mod edits;
mod messages;
mod positions;
mod semantic_tokens;
#[cfg(test)]
mod tests;
mod worker;

use std::collections::HashMap;
use std::path::PathBuf;
use std::thread;

use crossbeam_channel::{Sender, unbounded};
use serde_json::Value;

use super::rename::{RenameReply, RenameRequest};
use super::tokens::{TokenKind, TokenReceiver};
use super::{LanguageServer, OpenDocument};
use crate::process::launcher::{Launch, launch_program};
use worker::{Event, Worker};

/// How an extension describes a language server.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// A program in the `PATH`, or a path inside of the extension's folder.
    pub command: String,
    pub arguments: Vec<String>,
    /// From the names in the language picker to the identifiers of the protocol.
    pub languages: HashMap<String, String>,
    /// What the names mean by which this server calls its token types, beyond the standard ones.
    pub token_kinds: HashMap<String, TokenKind>,
    pub initialization_options: Value,
    pub settings: Value,
    pub extension_folder: PathBuf,
}

/// Controls a server from the interface. The program starts with the first document that it is
/// responsible for, and ends when this is dropped.
pub struct LspServer {
    languages: HashMap<String, String>,
    events: Sender<Event>,
}

impl LspServer {
    pub fn new(config: ServerConfig, root: Option<PathBuf>) -> Self {
        let program = config.clone();
        Self::with_launcher(config, root, Box::new(move || {
            launch_program("language server", &program.command, &program.arguments, &program.extension_folder)
        }))
    }

    fn with_launcher(config: ServerConfig, root: Option<PathBuf>, launch: Launch) -> Self {
        let (sender, receiver) = unbounded();
        let languages = config.languages.clone();
        let worker = Worker::new(config, root, launch, sender.clone());
        thread::spawn(move || worker.run(&receiver));
        Self { languages, events: sender }
    }

    fn send(&self, event: Event) {
        // The worker only ends early by crashing. Unanswered replies then report the failure.
        let _ = self.events.send(event);
    }
}

impl Drop for LspServer {
    fn drop(&mut self) {
        self.send(Event::Stop);
    }
}

impl LanguageServer for LspServer {
    fn supports(&self, language: &str) -> bool {
        self.languages.contains_key(language)
    }

    fn update_documents(&self, documents: Vec<OpenDocument>) {
        self.send(Event::Documents(documents));
    }

    fn files_changed(&self, paths: &[PathBuf]) {
        self.send(Event::FilesChanged(paths.to_vec()));
    }

    fn rename(&self, request: RenameRequest, reply: RenameReply) {
        self.send(Event::Rename(request, reply));
    }

    fn send_tokens_to(&self, receiver: TokenReceiver) {
        self.send(Event::SendTokensTo(receiver));
    }
}
