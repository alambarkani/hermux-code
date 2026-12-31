use std::path::Path;

use ropey::Rope;
use serde_json::{Value, json};

use super::abilities::Abilities;
use super::code_info::{read_explanation, read_parameter_hints};
use super::definition::read_definitions;
use super::documents::SyncedDocuments;
use super::edits::read_workspace_edit;
use super::positions::PositionConverter;
use super::suggestions::{read_details, read_suggestions};
use crate::language::code_info::ParameterHints;
use crate::language::definition::Definition;
use crate::language::rename::{RenameReply, RenameRequest};
use crate::language::reply::Reply;
use crate::language::suggestions::{DetailsRequest, SuggestionDetails, SuggestionRequest, Suggestions};
use crate::language::text::{CodePosition, TextPosition};

const MAX_ATTEMPTS: usize = 10;
const TRIGGERED_BY_REQUEST: u8 = 1;
const TRIGGERED_BY_CHARACTER: u8 = 2;

/// Something that the editor wants to know, and who waits for the answer.
pub enum Question {
    Rename(RenameRequest, RenameReply),
    Suggest(SuggestionRequest, Reply<Suggestions>),
    DescribeSuggestion(DetailsRequest, Reply<SuggestionDetails>),
    Explain(CodePosition, Reply<Option<String>>),
    FindDefinitions(CodePosition, Reply<Vec<Definition>>),
    ParameterHints(CodePosition, Reply<Option<ParameterHints>>),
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
        matches!(self, Self::Rename(..) | Self::FindDefinitions(..))
    }

    pub fn refuse(self, reason: &str) {
        let reason = reason.to_owned();
        match self {
            Self::Rename(_, reply) => reply.send(Err(reason)),
            Self::Suggest(_, reply) => reply.send(Err(reason)),
            Self::DescribeSuggestion(_, reply) => reply.send(Err(reason)),
            Self::Explain(_, reply) => reply.send(Err(reason)),
            Self::FindDefinitions(_, reply) => reply.send(Err(reason)),
            Self::ParameterHints(_, reply) => reply.send(Err(reason)),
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
            Self::ParameterHints(..) => "textDocument/signatureHelp",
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
            Self::Explain(place, _) | Self::FindDefinitions(place, _) | Self::ParameterHints(place, _) => {
                &place.path
            }
        }
    }
}

impl AskedQuestion {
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
            Question::Rename(_, reply) => reply.send(result.and_then(|edit| read_workspace_edit(edit, documents))),
            Question::Suggest(_, reply) => reply.send(result.and_then(|answer| read_suggestions(answer, text))),
            Question::DescribeSuggestion(_, reply) => {
                reply.send(result.and_then(|answer| read_details(answer, &PositionConverter::new(&text))));
            }
            Question::Explain(_, reply) => reply.send(result.map(|answer| read_explanation(&answer))),
            Question::FindDefinitions(_, reply) => {
                reply.send(result.map(|answer| read_definitions(answer, documents)));
            }
            Question::ParameterHints(_, reply) => reply.send(result.map(|answer| read_parameter_hints(&answer))),
        }
    }
}
