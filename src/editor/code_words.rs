//! Fills the gaps of syntaxes, which leave many names and signs unmarked. This only goes by how
//! code looks in any language. Knowing better is up to language servers.

use std::ops::Range;
use std::sync::LazyLock;

use syntect::parsing::Scope;

use crate::language::tokens::{Token, TokenKind};

/// What the syntax says about a piece of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marking {
    /// Code without any marking of its own.
    Unmarked,
    Name,
    WordOperator,
    PropertyName,
    /// Text, comments and everything the theme colours well by itself.
    Other,
}

/// Finds the tokens in a piece of a line. Takes the scopes that apply to it, outermost first.
pub fn find_tokens(line: &str, piece: Range<usize>, scopes: &[Scope]) -> Vec<Token> {
    static KNOWN: LazyLock<KnownScopes> = LazyLock::new(KnownScopes::new);
    let marking = KNOWN.marking(scopes, &line[piece.clone()]);
    let kind_of_word = |word: &Range<usize>| match marking {
        Marking::Unmarked => Some(kind_by_look(line, word)),
        // Signs such as in `$Name` show that a name is a variable, whatever its spelling.
        Marking::Name if line[..word.start].ends_with(['$', '@', '%']) => None,
        Marking::Name => Some(kind_by_look(line, word))
            .filter(|kind| matches!(kind, TokenKind::Type | TokenKind::Constant)),
        Marking::WordOperator => Some(TokenKind::Keyword),
        Marking::PropertyName => Some(TokenKind::Function),
        Marking::Other => None,
    };
    if marking == Marking::Other {
        return Vec::new();
    }
    split_words(line, piece)
        .into_iter()
        .filter_map(|(range, is_word)| {
            let kind = if is_word {
                kind_of_word(&range)?
            } else if marking == Marking::Name {
                return None;
            } else {
                TokenKind::Punctuation
            };
            Some(Token { range, kind })
        })
        .collect()
}

struct KnownScopes {
    source: Scope,
    text: Scope,
    /// Sources without names, in which words are just text.
    plain_sources: Vec<Scope>,
    /// Scopes that say where something stands instead of what it is.
    groups: Vec<Scope>,
    comment: Scope,
    markup_content: Scope,
    property_name: Scope,
    names: Vec<Scope>,
    operator: Scope,
    illegal: Scope,
    rust: Scope,
}

impl KnownScopes {
    fn new() -> Self {
        let scope = |name: &str| Scope::new(name).expect("scope names are valid");
        let scopes = |names: &[&str]| names.iter().map(|name| scope(name)).collect();
        Self {
            source: scope("source"),
            text: scope("text"),
            plain_sources: scopes(&[
                "source.diff",
                "source.gitattributes",
                "source.gitignore",
                "source.regexp",
            ]),
            groups: scopes(&["meta", "new.expr"]),
            comment: scope("comment"),
            markup_content: scope("meta.jsx.children"),
            property_name: scope("meta.property-name"),
            names: scopes(&["variable.other", "variable.function"]),
            operator: scope("keyword.operator"),
            illegal: scope("invalid.illegal"),
            rust: scope("source.rust"),
        }
    }

    fn is_code(&self, scopes: &[Scope]) -> bool {
        let is_root = |scope: &&Scope| self.source.is_prefix_of(**scope) || self.text.is_prefix_of(**scope);
        scopes.iter().rev().find(is_root).is_some_and(|root| {
            !self.text.is_prefix_of(*root) && !self.plain_sources.iter().any(|plain| plain.is_prefix_of(*root))
        })
    }

    fn marking(&self, scopes: &[Scope], text: &str) -> Marking {
        let is_group = |scope: &Scope| self.groups.iter().any(|group| group.is_prefix_of(*scope));
        let is_comment = scopes.iter().any(|scope| self.comment.is_prefix_of(*scope));
        let Some(position) = scopes.iter().rposition(|scope| !is_group(scope)) else {
            return Marking::Other;
        };
        if is_comment || !self.is_code(scopes) {
            return Marking::Other;
        }
        let (scope, details) = (scopes[position], &scopes[position + 1..]);
        let is_within = |parent: Scope| details.iter().any(|scope| parent.is_prefix_of(*scope));
        let is_rust = || scopes.iter().any(|scope| self.rust.is_prefix_of(*scope));
        if self.source.is_prefix_of(scope) {
            if is_within(self.markup_content) {
                Marking::Other
            } else if is_within(self.property_name) {
                Marking::PropertyName
            } else {
                Marking::Unmarked
            }
        } else if self.illegal.is_prefix_of(scope) && is_rust() {
            // The syntax predates parts of Rust and takes them for mistakes.
            Marking::Unmarked
        } else if self.names.iter().any(|name| name.is_prefix_of(scope)) {
            Marking::Name
        } else if self.operator.is_prefix_of(scope) && text.starts_with(char::is_alphabetic) {
            Marking::WordOperator
        } else {
            Marking::Other
        }
    }
}

fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

/// Splits into words and what stands between them, without the white space.
fn split_words(line: &str, range: Range<usize>) -> Vec<(Range<usize>, bool)> {
    let mut parts: Vec<(Range<usize>, bool)> = Vec::new();
    for (offset, character) in line[range.clone()].char_indices() {
        if character.is_whitespace() {
            continue;
        }
        let start = range.start + offset;
        let end = start + character.len_utf8();
        let is_word = is_word_character(character);
        match parts.last_mut() {
            Some((last, last_is_word)) if last.end == start && *last_is_word == is_word => last.end = end,
            _ => parts.push((start..end, is_word)),
        }
    }
    parts
}

/// Goes by what follows a name and by the usual spelling of types and constants.
fn kind_by_look(line: &str, word: &Range<usize>) -> TokenKind {
    let name = &line[word.clone()];
    let starts_uppercase = name.trim_start_matches(['_', '$']).starts_with(char::is_uppercase);
    if name.starts_with(char::is_numeric) {
        TokenKind::Number
    } else if starts_uppercase && !name.contains(char::is_lowercase) && name.chars().count() > 1 {
        TokenKind::Constant
    } else if starts_uppercase {
        TokenKind::Type
    } else if line[word.end..].starts_with('(') {
        TokenKind::Function
    } else {
        TokenKind::Variable
    }
}
