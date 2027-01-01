use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::code_actions::{CodeAction, CodeActionRequest, CodeActionSteps, ServerHandle};
use super::code_info::ParameterHints;
use super::formatting::FormattingRequest;
use super::locations::CodeLocation;
use super::rename::{RenameReply, RenameRequest};
use super::reply::{Pending, Reply};
use super::reply_gathering::{Answers, gather};
use super::suggestions::{DetailsRequest, SuggestionDetails, SuggestionRequest, Suggestions, TypingTriggers};
use super::text::{CodePosition, TextEdit};
use super::{LanguageServer, NOT_SUPPORTED, OpenDocument};

const MAIN: usize = 0;

/// A server whose suggestions and explanations are joined by those of supplements. It answers
/// everything else alone.
pub struct SupplementedServer {
    /// The main server first.
    servers: Vec<Arc<dyn LanguageServer>>,
}

/// Leads back to the server that made a suggestion.
#[derive(Serialize, Deserialize)]
struct SuggestionOrigin {
    server: usize,
    handle: Value,
}

impl SupplementedServer {
    pub fn new(main: Option<Arc<dyn LanguageServer>>, supplements: Vec<Arc<dyn LanguageServer>>) -> Self {
        let main = main.unwrap_or_else(|| Arc::new(MissingServer));
        Self { servers: std::iter::once(main).chain(supplements).collect() }
    }

    fn main(&self) -> &dyn LanguageServer {
        &*self.servers[MAIN]
    }

    /// Asks the servers with these positions.
    fn ask<T: Send + 'static>(
        &self,
        servers: impl Iterator<Item = usize>,
        ask: impl Fn(&dyn LanguageServer, Reply<T>),
    ) -> Vec<(usize, Pending<T>)> {
        servers
            .map(|server| {
                let (reply, pending) = Pending::new(|| {});
                ask(&*self.servers[server], reply);
                (server, pending)
            })
            .collect()
    }
}

impl LanguageServer for SupplementedServer {
    fn supports(&self, language: &str) -> bool {
        self.servers.iter().any(|server| server.supports(language))
    }

    fn update_documents(&self, documents: Vec<OpenDocument>) {
        for server in &self.servers {
            server.update_documents(documents.clone());
        }
    }

    fn files_changed(&self, paths: &[PathBuf]) {
        for server in &self.servers {
            server.files_changed(paths);
        }
    }

    fn file_saved(&self, path: &Path) {
        for server in &self.servers {
            server.file_saved(path);
        }
    }

    fn typing_triggers(&self) -> TypingTriggers {
        let mut triggers = self.main().typing_triggers();
        for supplement in &self.servers[MAIN + 1..] {
            triggers.suggestions.extend(supplement.typing_triggers().suggestions);
        }
        triggers
    }

    fn suggest(&self, request: SuggestionRequest, reply: Reply<Suggestions>) {
        let wants_to_be_asked = |server: &usize| {
            request.trigger.is_none_or(|sign| self.servers[*server].typing_triggers().suggestions.contains(&sign))
        };
        let asked: Vec<usize> = (MAIN..self.servers.len()).filter(wants_to_be_asked).collect();
        let mut pending = self.ask(asked.into_iter(), |server, reply| server.suggest(request.clone(), reply));
        let main = match pending.first() {
            Some((MAIN, _)) => pending.remove(0).1,
            _ => refusal(),
        };
        gather(main, pending, |answer| !answer.items.is_empty(), combine_suggestions, reply);
    }

    fn describe_suggestion(&self, request: DetailsRequest, reply: Reply<SuggestionDetails>) {
        match SuggestionOrigin::deserialize(request.handle) {
            Ok(origin) if origin.server < self.servers.len() => {
                let request = DetailsRequest { path: request.path, handle: origin.handle };
                self.servers[origin.server].describe_suggestion(request, reply);
            }
            _ => reply.send(Err("The suggestion is not known any more.".to_owned())),
        }
    }

    fn explain(&self, at: CodePosition, reply: Reply<Option<String>>) {
        let mut pending = self.ask(MAIN..self.servers.len(), |server, reply| server.explain(at.clone(), reply));
        let (_, main) = pending.remove(MAIN);
        gather(main, pending, Option::is_some, combine_explanations, reply);
    }

    fn rename(&self, request: RenameRequest, reply: RenameReply) {
        self.main().rename(request, reply);
    }

    fn find_definitions(&self, at: CodePosition, reply: Reply<Vec<CodeLocation>>) {
        self.main().find_definitions(at, reply);
    }

    fn find_references(&self, at: CodePosition, reply: Reply<Vec<CodeLocation>>) {
        self.main().find_references(at, reply);
    }

    fn parameter_hints(&self, at: CodePosition, reply: Reply<Option<ParameterHints>>) {
        self.main().parameter_hints(at, reply);
    }

    fn format(&self, request: FormattingRequest, reply: Reply<Vec<TextEdit>>) {
        self.main().format(request, reply);
    }

    fn find_code_actions(&self, request: CodeActionRequest, reply: Reply<Vec<CodeAction>>) {
        self.main().find_code_actions(request, reply);
    }

    fn resolve_code_action(&self, action: ServerHandle, reply: Reply<CodeActionSteps>) {
        self.main().resolve_code_action(action, reply);
    }

    fn run_command(&self, command: ServerHandle, reply: Reply<()>) {
        self.main().run_command(command, reply);
    }
}

fn refusal<T>() -> Pending<T> {
    let (reply, pending) = Pending::new(|| {});
    reply.send(Err(NOT_SUPPORTED.to_owned()));
    pending
}

fn combine_suggestions(answers: Answers<Suggestions>) -> Result<Suggestions, String> {
    let has_something = answers.supplements.iter().any(|(_, answer)| !answer.items.is_empty());
    let (main, is_main_missing) = match answers.main {
        Some(Ok(main)) => (Some((MAIN, main)), false),
        Some(Err(error)) if !has_something => return Err(error),
        _ => (None, true),
    };
    let mut combined: Option<Suggestions> = None;
    for (server, mut answer) in main.into_iter().chain(answers.supplements) {
        for suggestion in &mut answer.items {
            let handle = suggestion.handle.take();
            suggestion.handle = handle.and_then(|handle| serde_json::to_value(SuggestionOrigin { server, handle }).ok());
        }
        match &mut combined {
            Some(combined) => {
                combined.is_complete &= answer.is_complete;
                combined.items.append(&mut answer.items);
            }
            None => combined = Some(answer),
        }
    }
    let mut combined = combined.ok_or(NOT_SUPPORTED)?;
    // The next letter asks the main server again.
    combined.is_complete &= !is_main_missing;
    Ok(combined)
}

fn combine_explanations(answers: Answers<Option<String>>) -> Result<Option<String>, String> {
    let (main, error) = match answers.main {
        Some(Ok(main)) => (main, None),
        Some(Err(error)) => (None, Some(error)),
        None => (None, None),
    };
    let supplements = answers.supplements.into_iter().filter_map(|(_, text)| text);
    let texts: Vec<String> = main.into_iter().chain(supplements).collect();
    match error {
        Some(error) if texts.is_empty() => Err(error),
        _ => Ok((!texts.is_empty()).then(|| texts.join("\n\n---\n\n"))),
    }
}

/// Stands in for the main server if only supplements know a language.
struct MissingServer;

impl LanguageServer for MissingServer {
    fn supports(&self, _language: &str) -> bool {
        false
    }

    fn update_documents(&self, _documents: Vec<OpenDocument>) {}

    fn files_changed(&self, _paths: &[PathBuf]) {}

    fn rename(&self, _request: RenameRequest, reply: RenameReply) {
        reply.send(Err(NOT_SUPPORTED.to_owned()));
    }
}

#[cfg(test)]
mod tests;
