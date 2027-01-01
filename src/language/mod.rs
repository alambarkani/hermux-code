//! The connection to language servers. The editor has none itself: extensions bring them.

pub mod activity;
pub mod code_actions;
pub mod code_info;
pub mod formatting;
pub mod locations;
pub mod lsp;
pub mod problems;
pub mod rename;
pub mod reply;
mod reply_gathering;
pub mod suggestion_filter;
pub mod suggestions;
mod supplemented_server;
pub mod text;
pub mod tokens;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ropey::Rope;

use activity::{ActivityReceiver, ServerActivity};
use code_actions::{CodeAction, CodeActionRequest, CodeActionSteps, EditProposalReceiver, ServerHandle};
use code_info::ParameterHints;
use formatting::FormattingRequest;
use locations::CodeLocation;
use problems::ProblemReceiver;
use rename::{RenameReply, RenameRequest};
use reply::Reply;
use suggestions::{DetailsRequest, SuggestionDetails, SuggestionRequest, Suggestions, TypingTriggers};
use supplemented_server::SupplementedServer;
use text::{CodePosition, TextEdit};
use tokens::TokenReceiver;

/// The text of an open file, which may have unsaved changes.
#[derive(Clone, Debug)]
pub struct OpenDocument {
    pub path: PathBuf,
    /// As in the language picker, for example `Rust`.
    pub language: String,
    pub text: Rope,
}

const NOT_SUPPORTED: &str = "This language server does not support that.";

/// Understands the code of one or more languages. Methods must not block: answers go to the
/// reply, from any thread. Requests always follow an update with the current documents.
pub trait LanguageServer: Send + Sync {
    /// Takes names as in the language picker, for example `Rust`.
    fn supports(&self, language: &str) -> bool;

    /// Receives all open documents that the server is responsible for, whenever one has changed.
    fn update_documents(&self, documents: Vec<OpenDocument>);

    /// Tells about files that were written, created or deleted on disk.
    fn files_changed(&self, paths: &[PathBuf]);

    fn rename(&self, request: RenameRequest, reply: RenameReply);

    /// Servers that can tell what the words in the open documents are do so from now on, for all
    /// of them and again after every change.
    fn send_tokens_to(&self, _receiver: TokenReceiver) {}

    /// Makes the server report mistakes in the code whenever it finds or no longer finds them.
    fn send_problems_to(&self, _receiver: ProblemReceiver) {}

    /// Makes the server tell what it is busy with, such as loading a project.
    fn report_activity_to(&self, _receiver: ActivityReceiver) {}

    /// Tells about an open file after an update with its text. Some mistakes are only looked for
    /// in saved files.
    fn file_saved(&self, _path: &Path) {}

    fn typing_triggers(&self) -> TypingTriggers {
        TypingTriggers::default()
    }

    fn suggest(&self, _request: SuggestionRequest, reply: Reply<Suggestions>) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }

    /// Only for suggestions with a handle, as long as the document has not changed since.
    fn describe_suggestion(&self, _request: DetailsRequest, reply: Reply<SuggestionDetails>) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }

    /// Explains a name in Markdown, or answers `None` if there is nothing to say.
    fn explain(&self, _at: CodePosition, reply: Reply<Option<String>>) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }

    /// Answers with nothing if the name is unknown.
    fn find_definitions(&self, _at: CodePosition, reply: Reply<Vec<CodeLocation>>) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }

    /// Finds where a name is used and defined, in all files of the project.
    fn find_references(&self, _at: CodePosition, reply: Reply<Vec<CodeLocation>>) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }

    /// Answers `None` outside of calls.
    fn parameter_hints(&self, _at: CodePosition, reply: Reply<Option<ParameterHints>>) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }

    /// Answers without edits if the layout is already as it should be.
    fn format(&self, _request: FormattingRequest, reply: Reply<Vec<TextEdit>>) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }

    /// Tells what can be done with a part of the code, the best first.
    fn find_code_actions(&self, _request: CodeActionRequest, reply: Reply<Vec<CodeAction>>) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }

    /// Finds out what an action does, as long as no open document has changed since it was offered.
    fn resolve_code_action(&self, _action: ServerHandle, reply: Reply<CodeActionSteps>) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }

    /// Runs the command of an action after its edits have been made. Answers once it is done.
    fn run_command(&self, _command: ServerHandle, reply: Reply<()>) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }

    /// Commands propose the edits that they want to make here.
    fn propose_edits_to(&self, _receiver: EditProposalReceiver) {}
}

#[derive(Default)]
pub struct LanguageServers {
    main: Vec<Arc<dyn LanguageServer>>,
    /// They only add suggestions and explanations to those of the main servers.
    supplements: Vec<Arc<dyn LanguageServer>>,
}

impl LanguageServers {
    pub fn register(&mut self, server: Arc<dyn LanguageServer>) {
        self.main.push(server);
    }

    pub fn register_supplement(&mut self, server: Arc<dyn LanguageServer>) {
        self.supplements.push(server);
    }

    /// If several main servers support a language, the one registered first is responsible.
    pub fn for_language(&self, language: &str) -> Option<Arc<dyn LanguageServer>> {
        let main = self.main.iter().find(|server| server.supports(language)).cloned();
        let supplements: Vec<_> = self.supplements.iter().filter(|server| server.supports(language)).cloned().collect();
        if supplements.is_empty() {
            return main;
        }
        Some(Arc::new(SupplementedServer::new(main, supplements)))
    }

    pub fn update_documents(&self, documents: &[OpenDocument]) {
        let mut groups: Vec<Vec<OpenDocument>> = vec![Vec::new(); self.main.len()];
        for document in documents {
            let responsible = self.main.iter().position(|server| server.supports(&document.language));
            if let Some(index) = responsible {
                groups[index].push(document.clone());
            }
        }
        for (server, documents) in self.main.iter().zip(groups) {
            server.update_documents(documents);
        }
        for server in &self.supplements {
            let supported = documents.iter().filter(|document| server.supports(&document.language));
            server.update_documents(supported.cloned().collect());
        }
    }

    pub fn send_tokens_to(&self, receiver: &TokenReceiver) {
        for server in &self.main {
            server.send_tokens_to(Arc::clone(receiver));
        }
    }

    pub fn send_problems_to(&self, receiver: &ProblemReceiver) {
        for server in &self.main {
            server.send_problems_to(Arc::clone(receiver));
        }
    }

    pub fn report_activities_to(&self, receiver: &Arc<dyn Fn(ServerActivity) + Send + Sync>) {
        for (index, server) in self.all().enumerate() {
            let receive = Arc::clone(receiver);
            server.report_activity_to(Arc::new(move |activity| receive(ServerActivity { server: index, activity })));
        }
    }

    pub fn propose_edits_to(&self, receiver: &EditProposalReceiver) {
        for server in &self.main {
            server.propose_edits_to(Arc::clone(receiver));
        }
    }

    pub fn files_changed<'a>(&self, paths: impl IntoIterator<Item = &'a Path>) {
        let paths: Vec<PathBuf> = paths.into_iter().map(Path::to_path_buf).collect();
        for server in self.all() {
            server.files_changed(&paths);
        }
    }

    fn all(&self) -> impl Iterator<Item = &Arc<dyn LanguageServer>> {
        self.main.iter().chain(&self.supplements)
    }
}
