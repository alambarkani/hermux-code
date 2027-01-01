//! Talks to language servers that run as programs of their own, in the Language Server Protocol.

mod abilities;
mod code_actions;
mod code_info;
mod connection;
mod documents;
mod edits;
mod formatting;
mod locations;
mod messages;
mod positions;
mod problems;
mod progress;
mod questions;
mod semantic_tokens;
mod suggestions;
#[cfg(test)]
mod tests;
mod worker;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use crossbeam_channel::{Sender, unbounded};
use serde_json::Value;

use super::activity::ActivityReceiver;
use super::code_actions::{CodeAction, CodeActionRequest, CodeActionSteps, EditProposalReceiver, ServerHandle};
use super::code_info::ParameterHints;
use super::formatting::FormattingRequest;
use super::locations::CodeLocation;
use super::problems::ProblemReceiver;
use super::rename::{RenameReply, RenameRequest};
use super::reply::Reply;
use super::suggestions::{DetailsRequest, SuggestionDetails, SuggestionRequest, Suggestions, TypingTriggers};
use super::text::{CodePosition, TextEdit};
use super::tokens::{TokenKind, TokenReceiver};
use super::{LanguageServer, OpenDocument};
use crate::editor::text_encoding::TextEncoding;
use crate::process::launcher::{Launch, launch_program};
use questions::Question;
use worker::{Event, Worker};

/// How an extension describes a language server.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Tells the user which server something is about.
    pub name: String,
    /// A program in the `PATH`, or a path inside of the extension's folder.
    pub command: String,
    pub arguments: Vec<String>,
    /// Variables that the program gets in addition to those of the editor.
    pub environment: HashMap<String, String>,
    /// From the names in the language picker to the identifiers of the protocol.
    pub languages: HashMap<String, String>,
    /// What the names mean by which this server calls its token types, beyond the standard ones.
    pub token_kinds: HashMap<String, TokenKind>,
    pub initialization_options: Value,
    pub settings: Value,
    /// Only adds suggestions and explanations to those of the language's main server.
    pub is_supplement: bool,
    pub extension_folder: PathBuf,
}

/// What a language server works on.
pub struct Workspace {
    pub root: Option<PathBuf>,
    /// For files that are neither UTF-8 nor UTF-16.
    pub fallback_encoding: TextEncoding,
}

/// Controls a server from the interface. The program starts with the first document that it is
/// responsible for, and ends when this is dropped.
pub struct LspServer {
    languages: HashMap<String, String>,
    typing_triggers: Arc<Mutex<TypingTriggers>>,
    events: Sender<Event>,
}

impl LspServer {
    pub fn new(config: ServerConfig, workspace: Workspace) -> Self {
        let program = config.clone();
        Self::with_launcher(config, workspace, Box::new(move || {
            launch_program(
                "language server",
                &program.command,
                &program.arguments,
                &program.environment,
                &program.extension_folder,
            )
        }))
    }

    fn with_launcher(config: ServerConfig, workspace: Workspace, launch: Launch) -> Self {
        let (sender, receiver) = unbounded();
        let typing_triggers = Arc::default();
        let languages = config.languages.clone();
        let worker = Worker::new(config, workspace, launch, sender.clone(), Arc::clone(&typing_triggers));
        thread::spawn(move || worker.run(&receiver));
        Self { languages, typing_triggers, events: sender }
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
        self.send(Event::Ask(Question::Rename(request, reply)));
    }

    fn send_tokens_to(&self, receiver: TokenReceiver) {
        self.send(Event::SendTokensTo(receiver));
    }

    fn send_problems_to(&self, receiver: ProblemReceiver) {
        self.send(Event::SendProblemsTo(receiver));
    }

    fn report_activity_to(&self, receiver: ActivityReceiver) {
        self.send(Event::ReportActivityTo(receiver));
    }

    fn file_saved(&self, path: &Path) {
        self.send(Event::Saved(path.to_path_buf()));
    }

    fn typing_triggers(&self) -> TypingTriggers {
        self.typing_triggers.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn suggest(&self, request: SuggestionRequest, reply: Reply<Suggestions>) {
        self.send(Event::Ask(Question::Suggest(request, reply)));
    }

    fn describe_suggestion(&self, request: DetailsRequest, reply: Reply<SuggestionDetails>) {
        self.send(Event::Ask(Question::DescribeSuggestion(request, reply)));
    }

    fn explain(&self, at: CodePosition, reply: Reply<Option<String>>) {
        self.send(Event::Ask(Question::Explain(at, reply)));
    }

    fn find_definitions(&self, at: CodePosition, reply: Reply<Vec<CodeLocation>>) {
        self.send(Event::Ask(Question::FindDefinitions(at, reply)));
    }

    fn parameter_hints(&self, at: CodePosition, reply: Reply<Option<ParameterHints>>) {
        self.send(Event::Ask(Question::ParameterHints(at, reply)));
    }

    fn find_references(&self, at: CodePosition, reply: Reply<Vec<CodeLocation>>) {
        self.send(Event::Ask(Question::FindReferences(at, reply)));
    }

    fn format(&self, request: FormattingRequest, reply: Reply<Vec<TextEdit>>) {
        self.send(Event::Ask(Question::Format(request, reply)));
    }

    fn find_code_actions(&self, request: CodeActionRequest, reply: Reply<Vec<CodeAction>>) {
        self.send(Event::Ask(Question::FindCodeActions(request, reply)));
    }

    fn resolve_code_action(&self, action: ServerHandle, reply: Reply<CodeActionSteps>) {
        self.send(Event::Ask(Question::ResolveCodeAction(action, reply)));
    }

    fn run_command(&self, command: ServerHandle, reply: Reply<()>) {
        self.send(Event::Ask(Question::RunCommand(command, reply)));
    }

    fn propose_edits_to(&self, receiver: EditProposalReceiver) {
        self.send(Event::ProposeEditsTo(receiver));
    }
}
