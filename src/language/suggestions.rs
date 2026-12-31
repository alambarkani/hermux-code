//! What could be typed next.

use std::path::PathBuf;

use ropey::Rope;
use serde_json::Value;

use super::text::{CodePosition, TextEdit, TextPosition};

#[derive(Clone, Debug)]
pub struct SuggestionRequest {
    pub at: CodePosition,
    /// The sign that was just typed, if it is one after which the server wants to be asked.
    pub trigger: Option<char>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestionKind {
    Function,
    Method,
    Variable,
    Property,
    Type,
    Namespace,
    Constant,
    Keyword,
    Snippet,
    Other,
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub label: String,
    /// A short addition to the label, such as where something would be imported from.
    pub origin: String,
    pub signature: String,
    pub kind: SuggestionKind,
    /// What the typed text is compared with.
    pub filter_text: String,
    pub sort_text: String,
    pub inserted: String,
    /// Whether the inserted text has places to fill in, such as `${1:name}`.
    pub is_snippet: bool,
    /// The text to replace. Without it, the typed part of the word is replaced.
    pub replaced: Option<(TextPosition, TextPosition)>,
    pub details: SuggestionDetails,
    /// By which the server knows the suggestion again, if it has more details.
    pub handle: Option<Value>,
}

/// What takes a server longer to find out than the suggestion itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SuggestionDetails {
    /// Markdown.
    pub documentation: String,
    /// Changes elsewhere in the file that belong to the suggestion, such as an import.
    pub extra_edits: Vec<TextEdit>,
}

#[derive(Clone, Debug)]
pub struct DetailsRequest {
    pub path: PathBuf,
    pub handle: Value,
}

#[derive(Clone, Debug)]
pub struct Suggestions {
    /// The text that all positions refer to.
    pub text: Rope,
    pub items: Vec<Suggestion>,
    /// Whether typing on only narrows the list. The server has to be asked again otherwise.
    pub is_complete: bool,
}

/// Signs after which a server wants to be asked while somebody types.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypingTriggers {
    pub suggestions: Vec<char>,
    pub parameters: Vec<char>,
}
