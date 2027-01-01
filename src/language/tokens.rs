//! What the words in a file are. Language servers decide that, and the theme decides on colours.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use ropey::Rope;
use serde::Deserialize;

/// Every kind that the editor has a colour for. Languages only use those that they have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub enum TokenKind {
    Keyword,
    Variable,
    Parameter,
    Property,
    Function,
    Method,
    Macro,
    Type,
    TypeParameter,
    Namespace,
    Constant,
    String,
    Number,
    Comment,
    Operator,
    Punctuation,
    Decorator,
    Label,
    /// Nothing the language knows, such as a misspelled keyword.
    Unrecognized,
}

impl TokenKind {
    const NAMES: [(&'static str, Self); 19] = [
        ("keyword", Self::Keyword),
        ("variable", Self::Variable),
        ("parameter", Self::Parameter),
        ("property", Self::Property),
        ("function", Self::Function),
        ("method", Self::Method),
        ("macro", Self::Macro),
        ("type", Self::Type),
        ("typeParameter", Self::TypeParameter),
        ("namespace", Self::Namespace),
        ("constant", Self::Constant),
        ("string", Self::String),
        ("number", Self::Number),
        ("comment", Self::Comment),
        ("operator", Self::Operator),
        ("punctuation", Self::Punctuation),
        ("decorator", Self::Decorator),
        ("label", Self::Label),
        ("unrecognized", Self::Unrecognized),
    ];

    #[cfg(test)]
    pub fn all() -> impl Iterator<Item = Self> {
        Self::NAMES.into_iter().map(|(_, kind)| kind)
    }

    pub fn names() -> impl Iterator<Item = &'static str> {
        Self::NAMES.into_iter().map(|(name, _)| name)
    }

    /// Takes the name used in themes and extensions.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::NAMES.iter().find(|(known, _)| *known == name).map(|(_, kind)| *kind)
    }
}

impl TryFrom<String> for TokenKind {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        Self::from_name(&name).ok_or_else(|| {
            let names: Vec<&str> = Self::names().collect();
            format!("unknown token kind \"{name}\". Use one of: {}.", names.join(", "))
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// Bytes in the line.
    pub range: Range<usize>,
    pub kind: TokenKind,
}

/// The tokens of a file for one state of its text.
#[derive(Clone, Debug)]
pub struct DocumentTokens {
    pub path: PathBuf,
    pub text: Rope,
    /// For each line of the text, from left to right.
    pub lines: Vec<Vec<Token>>,
}

/// Takes the tokens of any open file, from any thread.
pub type TokenReceiver = Arc<dyn Fn(DocumentTokens) + Send + Sync>;
