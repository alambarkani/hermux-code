use std::path::Path;

use ropey::Rope;
use serde_json::{Value, json};

use super::abilities::Abilities;
use super::code_actions::{self, read_code_actions, read_steps};
use super::code_info::{read_explanation, read_parameter_hints};
use super::documents::SyncedDocuments;
use super::edits::read_rename;
use super::formatting::{formatting_options, read_formatting};
use super::locations::read_locations;
use super::positions::PositionConverter;
use super::suggestions::{read_details, read_suggestions};
use crate::language::code_actions::{CodeAction, CodeActionRequest, CodeActionSteps, ServerHandle};
use crate::language::code_info::ParameterHints;
use crate::language::formatting::FormattingRequest;
use crate::language::locations::CodeLocation;
use crate::language::rename::{RenameReply, RenameRequest};
use crate::language::reply::Reply;
use crate::language::suggestions::{DetailsRequest, SuggestionDetails, SuggestionRequest, Suggestions};
use crate::language::text::{CodePosition, TextEdit, TextPosition};

const MAX_ATTEMPTS: usize = 10;
const TRIGGERED_BY_REQUEST: u8 = 1;
const TRIGGERED_BY_CHARACTER: u8 = 2;

/// Something that the editor wants to know, and who waits for the answer.
pub enum Question {
    Rename(RenameRequest, RenameReply),
    Suggest(SuggestionRequest, Reply<Suggestions>),
    DescribeSuggestion(DetailsRequest, Reply<SuggestionDetails>),
    Explain(CodePosition, Reply<Option<String>>),
    FindDefinitions(CodePosition, Reply<Vec<CodeLocation>>),
    FindReferences(CodePosition, Reply<Vec<CodeLocation>>),
    ParameterHints(CodePosition, Reply<Option<ParameterHints>>),
    Format(FormattingRequest, Reply<Vec<TextEdit>>),
    FindCodeActions(CodeActionRequest, Reply<Vec<CodeAction>>),
    ResolveCodeAction(ServerHandle, Reply<CodeActionSteps>),
    RunCommand(ServerHandle, Reply<()>),
}

/// A question as the protocol asks it.
pub struct AskedQuestion {
    question: Question,
    /// The text at the time, which the positions of the answer refer to.
    text: Rope,
    attempts: usize,
}

impl Question {
    /// Whether to wait for a server that is still starting. Other answers would come too late.
    pub fn is_worth_waiting(&self) -> bool {
        match self {
            Self::Rename(..) | Self::FindDefinitions(..) | Self::FindReferences(..) | Self::FindCodeActions(..) => true,
            Self::Format(request, _) => request.waits_for_server,
            _ => false,
        }
    }

    pub fn refuse(self, reason: &str) {
        let reason = reason.to_owned();
        match self {
            Self::Rename(_, reply) => reply.send(Err(reason)),
            Self::Suggest(_, reply) => reply.send(Err(reason)),
            Self::DescribeSuggestion(_, reply) => reply.send(Err(reason)),
            Self::Explain(_, reply) => reply.send(Err(reason)),
            Self::FindDefinitions(_, reply) => reply.send(Err(reason)),
            Self::FindReferences(_, reply) => reply.send(Err(reason)),
            Self::ParameterHints(_, reply) => reply.send(Err(reason)),
            Self::Format(_, reply) => reply.send(Err(reason)),
            Self::FindCodeActions(_, reply) => reply.send(Err(reason)),
            Self::ResolveCodeAction(_, reply) => reply.send(Err(reason)),
            Self::RunCommand(_, reply) => reply.send(Err(reason)),
        }
    }

    /// Why the server cannot be asked this, if so.
    pub fn obstacle(&self, abilities: &Abilities) -> Option<&'static str> {
        let (is_able, obstacle) = match self {
            Self::Rename(..) => (abilities.can_rename, "This language server cannot rename."),
            Self::Suggest(..) => (abilities.can_suggest, "This language server makes no suggestions."),
            Self::DescribeSuggestion(..) => {
                (abilities.can_describe_suggestions, "This language server has no more details.")
            }
            Self::Explain(..) => (abilities.can_explain, "This language server explains nothing."),
            Self::FindDefinitions(..) => {
                (abilities.can_find_definitions, "This language server does not find definitions.")
            }
            Self::ParameterHints(..) => {
                (abilities.can_hint_parameters, "This language server does not know about parameters.")
            }
            Self::FindReferences(..) => {
                (abilities.can_find_references, "This language server does not find references.")
            }
            Self::Format(..) => (abilities.can_format, "This language server cannot format."),
            Self::FindCodeActions(..) => {
                (abilities.can_offer_code_actions, "This language server offers no quick fixes.")
            }
            Self::ResolveCodeAction(..) => (true, ""),
            Self::RunCommand(command, _) => {
                let name = command.handle["command"].as_str();
                let is_known = name.is_some_and(|name| abilities.commands.iter().any(|known| known == name));
                (is_known, "This needs a command that neither the language server nor HermuxCode has.")
            }
        };
        (!is_able).then_some(obstacle)
    }

    pub fn method(&self) -> &'static str {
        match self {
            Self::Rename(..) => "textDocument/rename",
            Self::Suggest(..) => "textDocument/completion",
            Self::DescribeSuggestion(..) => "completionItem/resolve",
            Self::Explain(..) => "textDocument/hover",
            Self::FindDefinitions(..) => "textDocument/definition",
            Self::FindReferences(..) => "textDocument/references",
            Self::ParameterHints(..) => "textDocument/signatureHelp",
            Self::Format(..) => "textDocument/formatting",
            Self::FindCodeActions(..) => "textDocument/codeAction",
            Self::ResolveCodeAction(..) => "codeAction/resolve",
            Self::RunCommand(..) => "workspace/executeCommand",
        }
    }

    /// `None` if the server does not know the file.
    pub fn parameters(&self, documents: &SyncedDocuments) -> Option<Value> {
        let at = |path: &Path, position: TextPosition| {
            let position = PositionConverter::new(documents.text(path)?).to_lsp(position)?;
            Some(json!({"textDocument": {"uri": documents.uri(path)?}, "position": position}))
        };
        match self {
            Self::Rename(request, _) => {
                let mut parameters = at(&request.path, request.position)?;
                parameters["newName"] = json!(request.new_name);
                Some(parameters)
            }
            Self::Suggest(request, _) => {
                let mut parameters = at(&request.at.path, request.at.position)?;
                parameters["context"] = match request.trigger {
                    Some(trigger) => json!({"triggerKind": TRIGGERED_BY_CHARACTER, "triggerCharacter": trigger}),
                    None => json!({"triggerKind": TRIGGERED_BY_REQUEST}),
                };
                Some(parameters)
            }
            Self::DescribeSuggestion(request, _) => Some(request.handle.clone()),
            Self::Explain(place, _) | Self::FindDefinitions(place, _) | Self::ParameterHints(place, _) => {
                at(&place.path, place.position)
            }
            Self::FindReferences(place, _) => {
                let mut parameters = at(&place.path, place.position)?;
                parameters["context"] = json!({"includeDeclaration": true});
                Some(parameters)
            }
            Self::Format(request, _) => Some(json!({
                "textDocument": {"uri": documents.uri(&request.path)?},
                "options": formatting_options(request),
            })),
            Self::FindCodeActions(request, _) => code_actions::request_parameters(request, documents),
            Self::ResolveCodeAction(action, _) => Some(action.handle.clone()),
            Self::RunCommand(command, _) => {
                let mut parameters = json!({"command": command.handle["command"]});
                if command.handle["arguments"].is_array() {
                    parameters["arguments"] = command.handle["arguments"].clone();
                }
                Some(parameters)
            }
        }
    }

    /// Answers what the server has already told, and returns everything else.
    pub fn answer_from_known(self, abilities: &Abilities, documents: &SyncedDocuments) -> Option<Self> {
        match self {
            Self::ResolveCodeAction(action, reply)
                if code_actions::is_complete(&action.handle) || !abilities.can_complete_code_actions =>
            {
                reply.send(read_steps(action.handle, documents));
                None
            }
            question => Some(question),
        }
    }

    pub fn into_asked(self, documents: &SyncedDocuments, attempts: usize) -> AskedQuestion {
        let text = documents.text(self.path()).cloned().unwrap_or_default();
        AskedQuestion { question: self, text, attempts }
    }

    fn path(&self) -> &Path {
        match self {
            Self::Rename(request, _) => &request.path,
            Self::Suggest(request, _) => &request.at.path,
            Self::DescribeSuggestion(request, _) => &request.path,
            Self::Explain(place, _)
            | Self::FindDefinitions(place, _)
            | Self::FindReferences(place, _)
            | Self::ParameterHints(place, _) => &place.path,
            Self::Format(request, _) => &request.path,
            Self::FindCodeActions(request, _) => &request.path,
            Self::ResolveCodeAction(handle, _) | Self::RunCommand(handle, _) => &handle.path,
        }
    }
}

impl AskedQuestion {
    pub fn is_command(&self) -> bool {
        matches!(self.question, Question::RunCommand(..))
    }

    pub fn attempts(&self) -> usize {
        self.attempts
    }

    /// The question once more, unless its position belongs to a text that has changed.
    pub fn into_repeated(self, documents: &SyncedDocuments) -> Result<Question, Self> {
        let is_current = documents.text(self.question.path()).is_some_and(|text| text.is_instance(&self.text));
        if is_current && self.attempts < MAX_ATTEMPTS { Ok(self.question) } else { Err(self) }
    }

    pub fn refuse(self, reason: &str) {
        self.question.refuse(reason);
    }

    pub fn answer(self, result: Result<Value, String>, documents: &SyncedDocuments) {
        let text = self.text;
        match self.question {
            Question::Rename(_, reply) => reply.send(result.and_then(|edit| read_rename(edit, documents))),
            Question::Suggest(_, reply) => reply.send(result.and_then(|answer| read_suggestions(answer, text))),
            Question::DescribeSuggestion(_, reply) => {
                reply.send(result.and_then(|answer| read_details(answer, &PositionConverter::new(&text))));
            }
            Question::Explain(_, reply) => reply.send(result.map(|answer| read_explanation(&answer))),
            Question::FindDefinitions(_, reply) | Question::FindReferences(_, reply) => {
                reply.send(result.map(|answer| read_locations(answer, documents)));
            }
            Question::Format(_, reply) => reply.send(result.and_then(|answer| read_formatting(answer, &text))),
            Question::FindCodeActions(_, reply) => reply.send(result.map(read_code_actions)),
            Question::ResolveCodeAction(_, reply) => {
                reply.send(result.and_then(|action| read_steps(action, documents)));
            }
            Question::RunCommand(_, reply) => reply.send(result.map(|_| ())),
            Question::ParameterHints(_, reply) => reply.send(result.map(|answer| read_parameter_hints(&answer))),
        }
    }
}
