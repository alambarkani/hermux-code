use std::ops::Range;
use std::sync::LazyLock;

use syntect::parsing::Scope;

use super::css_properties;

/// What a piece of code is, for pieces whose colour does not follow from the syntax alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeRole {
    Keyword,
    Variable,
    Function,
    Type,
    Constant,
    Punctuation,
    /// Nothing the language knows, such as a misspelled keyword.
    Unrecognized,
}

/// What the syntax says about a piece of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marking {
    /// Code without any marking of its own.
    Unmarked,
    Name,
    WordOperator,
    /// Where a property name can stand, but the syntax does not know the name.
    UnmarkedProperty,
    Keyword,
    /// Text, comments and everything the theme colours well by itself.
    Other,
}

/// Languages whose rules for names are known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    Rust,
    Python,
    Go,
    JavaScript,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct Piece {
    range: Range<usize>,
    marking: Marking,
    language: Language,
}

/// Words that may follow a name.
const INFIX_WORDS: &[&str] = &[
    "and", "as", "async", "else", "extends", "for", "from", "if", "implements", "import", "in", "instanceof", "is",
    "not", "of", "or", "satisfies", "where",
];

/// Keywords that some syntaxes do not mark, mostly because they are also valid names.
fn is_contextual_keyword(language: Language, word: &str) -> bool {
    let words: &[&str] = match language {
        Language::Rust => &[
            "as", "async", "auto", "break", "const", "default", "dyn", "else", "enum", "extern", "fn", "for",
            "gen", "if", "impl", "in", "let", "loop", "macro_rules", "match", "mod", "move", "mut", "pub",
            "raw", "ref", "return", "safe", "static", "struct", "trait", "type", "union", "unsafe", "use",
            "where", "while",
        ],
        Language::Python => &["case", "match", "print", "type"],
        Language::JavaScript => &[
            "abstract", "accessor", "as", "asserts", "async", "await", "case", "class", "const", "declare",
            "delete", "enum", "export", "from", "function", "get", "global", "import", "infer",
            "interface", "is", "keyof", "let", "module", "namespace", "new", "of", "out", "override",
            "private", "protected", "public", "readonly", "require", "return", "satisfies", "set",
            "static", "throw", "type", "typeof", "unique", "using", "var", "void", "yield",
        ],
        Language::Go | Language::Unknown => &[],
    };
    words.contains(&word)
}

impl Piece {
    /// Takes the scopes that apply to the piece, outermost first.
    pub fn new(range: Range<usize>, text: &str, scopes: &[Scope]) -> Self {
        static KNOWN: LazyLock<KnownScopes> = LazyLock::new(KnownScopes::new);
        let source = scopes
            .iter()
            .rev()
            .find(|scope| KNOWN.source.is_prefix_of(**scope) || KNOWN.text.is_prefix_of(**scope))
            .filter(|scope| !KNOWN.is_plain_text(**scope));
        Self {
            marking: source.map_or(Marking::Other, |_| KNOWN.marking(scopes, &text[range.clone()])),
            language: source.map_or(Language::Unknown, |scope| KNOWN.language(*scope)),
            range,
        }
    }
}

struct KnownScopes {
    source: Scope,
    text: Scope,
    languages: Vec<(Scope, Language)>,
    /// Sources without names, in which words are just text.
    plain_sources: Vec<Scope>,
    /// Scopes that say where something stands instead of what it is.
    groups: Vec<Scope>,
    comment: Scope,
    illegal: Scope,
    rust: Scope,
    markup_content: Scope,
    property_name: Scope,
    names: Vec<Scope>,
    operator: Scope,
    keywords: Vec<Scope>,
}

impl KnownScopes {
    fn new() -> Self {
        let scope = |name: &str| Scope::new(name).expect("scope names are valid");
        let scopes = |names: &[&str]| names.iter().map(|name| scope(name)).collect();
        Self {
            source: scope("source"),
            text: scope("text"),
            languages: vec![
                (scope("source.rust"), Language::Rust),
                (scope("source.python"), Language::Python),
                (scope("source.go"), Language::Go),
                (scope("source.js"), Language::JavaScript),
                (scope("source.ts"), Language::JavaScript),
                (scope("source.tsx"), Language::JavaScript),
            ],
            plain_sources: scopes(&[
                "source.diff",
                "source.gitattributes",
                "source.gitignore",
                "source.regexp",
            ]),
            groups: scopes(&["meta", "new.expr"]),
            comment: scope("comment"),
            illegal: scope("invalid.illegal"),
            rust: scope("source.rust"),
            markup_content: scope("meta.jsx.children"),
            property_name: scope("meta.property-name"),
            names: scopes(&["variable.other", "variable.function"]),
            operator: scope("keyword.operator"),
            keywords: scopes(&["keyword", "storage"]),
        }
    }

    fn is_plain_text(&self, scope: Scope) -> bool {
        self.text.is_prefix_of(scope) || self.plain_sources.iter().any(|plain| plain.is_prefix_of(scope))
    }

    fn language(&self, source: Scope) -> Language {
        self.languages
            .iter()
            .find(|(scope, _)| scope.is_prefix_of(source))
            .map_or(Language::Unknown, |(_, language)| *language)
    }

    fn marking(&self, scopes: &[Scope], text: &str) -> Marking {
        let is_group = |scope: &Scope| self.groups.iter().any(|group| group.is_prefix_of(*scope));
        let is_comment = scopes.iter().any(|scope| self.comment.is_prefix_of(*scope));
        let Some(position) = scopes.iter().rposition(|scope| !is_group(scope)).filter(|_| !is_comment) else {
            return Marking::Other;
        };
        let (scope, details) = (scopes[position], &scopes[position + 1..]);
        let is_within = |parent: Scope| details.iter().any(|scope| parent.is_prefix_of(*scope));
        let is_one_of = |parents: &[Scope]| parents.iter().any(|parent| parent.is_prefix_of(scope));
        if self.source.is_prefix_of(scope) {
            if is_within(self.markup_content) {
                Marking::Other
            } else if is_within(self.property_name) {
                Marking::UnmarkedProperty
            } else {
                Marking::Unmarked
            }
        } else if self.illegal.is_prefix_of(scope) && scopes.iter().any(|scope| self.rust.is_prefix_of(*scope)) {
            // The syntax predates parts of Rust and takes them for mistakes.
            Marking::Unmarked
        } else if is_one_of(&self.names) {
            Marking::Name
        } else if self.operator.is_prefix_of(scope) && text.starts_with(char::is_alphabetic) {
            Marking::WordOperator
        } else if is_one_of(&self.keywords) {
            Marking::Keyword
        } else {
            Marking::Other
        }
    }
}

/// Finds the role of everything in a line that needs more than its marking to be coloured.
pub fn code_roles(line: &str, pieces: &[Piece]) -> Vec<(Range<usize>, CodeRole)> {
    let mut roles = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        match piece.marking {
            Marking::Other | Marking::Keyword => {}
            Marking::WordOperator => roles.push((piece.range.clone(), CodeRole::Keyword)),
            Marking::UnmarkedProperty => {
                roles.extend(split_words(line, piece.range.clone()).into_iter().map(|(range, is_word)| {
                    let role = if is_word { role_of_property(line, &range) } else { CodeRole::Punctuation };
                    (range, role)
                }));
            }
            Marking::Unmarked | Marking::Name => {
                let is_marked = piece.marking == Marking::Name;
                for (range, is_word) in split_words(line, piece.range.clone()) {
                    let role = if !is_word {
                        (!is_marked).then_some(CodeRole::Punctuation)
                    } else if let Some(role) = role_before_word(line, &range, &pieces[index..]) {
                        Some(role)
                    } else if is_marked && piece.language == Language::Unknown {
                        None
                    } else {
                        Some(role_of_name(line, &range))
                            .filter(|role| !is_marked || !matches!(role, CodeRole::Variable | CodeRole::Function))
                    };
                    roles.extend(role.map(|role| (range, role)));
                }
            }
        }
    }
    roles
}

fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '$'
}

fn is_word_start(character: char) -> bool {
    is_word_character(character) && !character.is_numeric()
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

/// The role of a name that stands directly before another word, if that decides it: most languages
/// allow this only for keywords. Takes the piece that contains the name and all pieces after it.
fn role_before_word(line: &str, word: &Range<usize>, pieces: &[Piece]) -> Option<CodeRole> {
    let language = pieces[0].language;
    let name = &line[word.clone()];
    let after = &line[word.end..];
    let next = after.trim_start();
    let is_before_word = next.len() < after.len() && next.starts_with(is_word_start);
    let is_decorator = line[..word.start].ends_with('@');
    if !is_before_word || !name.starts_with(is_word_start) || is_decorator {
        return None;
    }
    if is_contextual_keyword(language, name) {
        return Some(CodeRole::Keyword);
    }
    let next_start = line.len() - next.len();
    let next_end = next.find(|character| !is_word_character(character)).unwrap_or(next.len());
    let (next_word, rest) = next.split_at(next_end);
    let next_marking = pieces
        .iter()
        .find(|piece| piece.range.contains(&next_start))
        .map_or(Marking::Other, |piece| piece.marking);
    let is_out_of_place = match language {
        Language::Unknown => false,
        // Declarations such as `name Type` are valid, but `name call()` is not.
        Language::Go => rest.starts_with('(') && next_marking != Marking::Keyword,
        Language::Rust | Language::Python | Language::JavaScript => {
            next_marking != Marking::WordOperator && !INFIX_WORDS.contains(&next_word)
        }
    };
    is_out_of_place.then_some(CodeRole::Unrecognized)
}

/// Nested rules look like properties to the syntax, so only names before a colon count.
fn role_of_property(line: &str, word: &Range<usize>) -> CodeRole {
    let is_name_character = |character: char| character == '-' || is_word_character(character);
    let before = &line[..word.start];
    let start = before.trim_end_matches(is_name_character).len();
    let name_end = line[word.end..].trim_start_matches(is_name_character);
    let name = &line[start..line.len() - name_end.len()];
    let starts_declaration = matches!(line[..start].trim_end().chars().last(), None | Some('{' | ';'));
    if !starts_declaration || !name_end.trim_start().starts_with(':') || name_end.contains('{') {
        CodeRole::Variable
    } else if css_properties::is_property(name) {
        CodeRole::Function
    } else {
        CodeRole::Unrecognized
    }
}

/// Goes by what follows a name and by the usual spelling of types and constants.
fn role_of_name(line: &str, word: &Range<usize>) -> CodeRole {
    let name = &line[word.clone()];
    let after = &line[word.end..];
    let has_lowercase = name.contains(char::is_lowercase);
    let starts_uppercase = name.trim_start_matches(['_', '$']).starts_with(char::is_uppercase);
    if starts_uppercase && !has_lowercase && name.chars().count() > 1 {
        CodeRole::Constant
    } else if starts_uppercase {
        CodeRole::Type
    } else if name.starts_with(char::is_numeric) {
        CodeRole::Constant
    } else if ["(", "!(", "![", "!{", "! {", "::<"].iter().any(|call| after.starts_with(call)) {
        CodeRole::Function
    } else {
        CodeRole::Variable
    }
}
