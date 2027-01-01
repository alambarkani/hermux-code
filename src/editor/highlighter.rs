use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use eframe::egui::Color32;
use syntect::highlighting::{
    FontStyle, HighlightIterator, HighlightState, Highlighter as SyntectHighlighter, Style,
};
use syntect::parsing::{ParseState, Scope, ScopeStack, ScopeStackOp, SyntaxReference, SyntaxSet};

use super::code_words::find_tokens;
use super::document::{Document, LineChange};
use super::recolored_spans::RecoloredSpans;
use crate::language::tokens::Token;
use crate::theme::CodeTheme;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);

/// Longer lines, such as minified code, stay uncoloured because parsing them stalls typing.
const MAX_LINE_CHARS: usize = 5000;
const LINES_BETWEEN_SAVED_STATES: usize = 32;

/// Finds the syntax for a file name, falling back to its first line and then to plain text.
pub fn detect_syntax(file_name: &str, first_line: &str) -> &'static SyntaxReference {
    let extension = file_name.rsplit_once('.').map_or("", |(_, extension)| extension);
    let extension = match extension {
        "jsonc" | "json5" | "code-workspace" => "json",
        "mts" | "cts" => "ts",
        "mjs" | "cjs" => "js",
        "jsx" => "tsx",
        // Unity's UI Toolkit.
        "uxml" => "xml",
        "uss" | "tss" => "css",
        other => other,
    };
    SYNTAXES
        .find_syntax_by_extension(file_name)
        .or_else(|| SYNTAXES.find_syntax_by_extension(extension))
        .or_else(|| SYNTAXES.find_syntax_by_first_line(first_line))
        .unwrap_or_else(|| SYNTAXES.find_syntax_plain_text())
}

/// Looks up a syntax by its exact name.
pub fn find_syntax(name: &str) -> &'static SyntaxReference {
    SYNTAXES
        .find_syntax_by_name(name)
        .unwrap_or_else(|| SYNTAXES.find_syntax_plain_text())
}

/// Names of all syntaxes in alphabetical order.
pub fn syntax_names() -> Vec<&'static str> {
    let mut names: Vec<&str> = SYNTAXES
        .syntaxes()
        .iter()
        .filter(|syntax| !syntax.hidden)
        .map(|syntax| syntax.name.as_str())
        .collect();
    names.sort_unstable_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// The marker that starts a line comment, or `None` for languages without one.
pub fn line_comment_prefix(syntax_name: &str) -> Option<&'static str> {
    Some(match syntax_name {
        "Plain Text" | "HTML" | "XML" | "CSS" | "Markdown" | "JSON" => return None,
        "Python" | "Ruby" | "YAML" | "TOML" | "Makefile" | "Perl" | "R" | "PowerShell" | "Elixir"
        | "CMake" | "Dockerfile" | "Nix" | "Git Ignore" | "DotENV" => "#",
        name if name.starts_with("Bourne") || name.contains("Shell") || name.contains("bash") => "#",
        "SQL" | "Lua" | "Haskell" | "Elm" => "--",
        "INI" | "Lisp" | "Clojure" => ";",
        "LaTeX" | "TeX" | "Erlang" | "MATLAB" => "%",
        "Batch File" => "REM",
        _ => "//",
    })
}

/// Colours a short piece of code, such as an example. Takes the name or file extension of its
/// language and returns its lines.
pub fn highlight_text(text: &str, language: &str, theme: &Arc<CodeTheme>) -> Vec<(String, Vec<Span>)> {
    const TIME_LIMIT: Duration = Duration::from_millis(20);
    let syntax = SYNTAXES.find_syntax_by_token(language).unwrap_or_else(|| SYNTAXES.find_syntax_plain_text());
    let mut document = Document::untitled(0);
    document.insert(text);
    let mut highlighter = Highlighter::new(syntax, Arc::clone(theme));
    highlighter.advance(&document, TIME_LIMIT);
    (0..document.line_count()).map(|line| (document.line_text(line), highlighter.spans(line).to_vec())).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    /// Byte offset in the line where this span stops and the next begins.
    pub end: usize,
    pub color: Color32,
    pub italic: bool,
    pub bold: bool,
}

impl Span {
    fn new(end: usize, style: Style) -> Self {
        Self {
            end,
            color: color_of(style),
            italic: style.font_style.contains(FontStyle::ITALIC),
            bold: style.font_style.contains(FontStyle::BOLD),
        }
    }
}

fn color_of(style: Style) -> Color32 {
    Color32::from_rgb(style.foreground.r, style.foreground.g, style.foreground.b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SymbolKind {
    Function,
    Type,
    Module,
    Heading,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
}

#[derive(Clone, PartialEq)]
struct ParserState {
    parse: ParseState,
    highlight: HighlightState,
}

#[derive(Clone, Default)]
struct HighlightedLine {
    spans: Vec<Span>,
    symbol: Option<Symbol>,
    /// Parser state before this line, kept only for some lines.
    state_before: Option<Box<ParserState>>,
}

/// Colours a document a few lines at a time and re-parses only what an edit changed.
pub struct Highlighter {
    syntax: &'static SyntaxReference,
    theme: Arc<CodeTheme>,
    lines: Vec<HighlightedLine>,
    /// Lines before this index are up to date.
    next_line: usize,
    /// Lines up to here were edited, so parsing may not stop early before it.
    edited_until: usize,
    /// How far parsing had come before the last edit.
    parsed_until: usize,
    state: ParserState,
    revision: u64,
}

impl Highlighter {
    pub fn new(syntax: &'static SyntaxReference, theme: Arc<CodeTheme>) -> Self {
        Self {
            syntax,
            state: initial_state(syntax, &theme),
            theme,
            lines: Vec::new(),
            next_line: 0,
            edited_until: 0,
            parsed_until: 0,
            revision: 0,
        }
    }

    pub fn syntax_name(&self) -> &'static str {
        &self.syntax.name
    }

    pub fn theme(&self) -> &CodeTheme {
        &self.theme
    }

    pub fn set_theme(&mut self, theme: Arc<CodeTheme>) {
        *self = Self::new(self.syntax, theme);
    }

    /// Changes when any line gets new colours or symbols.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn spans(&self, line: usize) -> &[Span] {
        self.lines.get(line).map_or(&[], |line| &line.spans)
    }

    pub fn symbols(&self) -> impl Iterator<Item = (usize, &Symbol)> {
        self.lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| Some((index, line.symbol.as_ref()?)))
    }

    /// Moves existing results along with the text and marks the edited lines as outdated.
    pub fn apply_changes(&mut self, changes: &[LineChange]) {
        for change in changes {
            let first = change.first_line;
            let restart = self.restart_point(first);
            if first < self.lines.len() {
                let removed_end = (first + change.removed_lines + 1).min(self.lines.len());
                let stale = self.lines[first].clone();
                let mut replacement = vec![HighlightedLine::default(); change.added_lines + 1];
                replacement[0].spans = stale.spans;
                self.lines.splice(first..removed_end, replacement);
            }
            let moved = |line: usize| {
                if line > first {
                    (line + change.added_lines).saturating_sub(change.removed_lines).max(first)
                } else {
                    line
                }
            };
            self.parsed_until = moved(self.parsed_until.max(self.next_line));
            self.edited_until = moved(self.edited_until).max(first + change.added_lines + 1);
            if restart < self.next_line {
                self.next_line = restart;
                self.state = match &self.lines[restart].state_before {
                    Some(state) => (**state).clone(),
                    None => initial_state(self.syntax, &self.theme),
                };
            }
        }
    }

    fn restart_point(&self, line: usize) -> usize {
        (0..self.lines.len().min(line + 1))
            .rev()
            .find(|index| self.lines[*index].state_before.is_some())
            .unwrap_or(0)
    }

    /// Parses until done or out of time. Returns whether work is left.
    pub fn advance(&mut self, document: &Document, budget: Duration) -> bool {
        let started = Instant::now();
        let line_count = document.line_count();
        self.lines.resize_with(line_count, HighlightedLine::default);
        if self.next_line >= line_count {
            return false;
        }
        self.revision += 1;
        let theme = Arc::clone(&self.theme);
        let highlighter = SyntectHighlighter::new(&theme.syntax);
        while self.next_line < line_count {
            let index = self.next_line;
            let caught_up = index >= self.edited_until
                && index < self.parsed_until
                && self.lines[index].state_before.as_deref() == Some(&self.state);
            if caught_up {
                self.next_line = self.parsed_until.min(line_count);
                if self.next_line < line_count {
                    self.next_line = self.restart_point(self.next_line).max(index + 1);
                    if let Some(state) = &self.lines[self.next_line].state_before {
                        self.state = (**state).clone();
                    } else {
                        self.next_line = index;
                        self.parsed_until = index;
                    }
                }
                self.edited_until = 0;
                continue;
            }
            self.highlight_line(document, index, &highlighter);
            self.next_line += 1;
            if index.is_multiple_of(16) && started.elapsed() > budget {
                return true;
            }
        }
        self.parsed_until = line_count;
        self.edited_until = 0;
        false
    }

    fn highlight_line(
        &mut self,
        document: &Document,
        index: usize,
        highlighter: &SyntectHighlighter,
    ) {
        let keeps_state = index.is_multiple_of(LINES_BETWEEN_SAVED_STATES)
            || self.lines[index].state_before.is_some();
        let state_before = keeps_state.then(|| Box::new(self.state.clone()));
        let mut line = HighlightedLine {
            state_before,
            ..HighlightedLine::default()
        };
        if document.line_length(index) <= MAX_LINE_CHARS {
            let text = format!("{}\n", document.line_text(index));
            if let Ok(operations) = self.state.parse.parse_line(&text, &SYNTAXES) {
                line.symbol = find_symbol(&text, &operations);
                let tokens = unmarked_tokens(self.state.highlight.path.clone(), &text, &operations);
                let spans =
                    HighlightIterator::new(&mut self.state.highlight, &operations, &text, highlighter)
                        .scan(0, |end, (style, piece)| {
                            *end += piece.len();
                            Some(Span::new(*end, style))
                        })
                        .collect();
                line.spans = RecoloredSpans::with_tokens(spans, &tokens, &self.theme);
            }
        }
        self.lines[index] = line;
    }
}

/// The tokens that the syntax itself leaves without a marking.
fn unmarked_tokens(mut scopes: ScopeStack, text: &str, operations: &[(usize, ScopeStackOp)]) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut start = 0;
    let steps = operations.iter().map(|(offset, operation)| (*offset, Some(operation)));
    for (end, operation) in steps.chain([(text.len(), None)]) {
        if start < end {
            tokens.extend(find_tokens(text, start..end, scopes.as_slice()));
            start = end;
        }
        if operation.is_some_and(|operation| scopes.apply(operation).is_err()) {
            break;
        }
    }
    tokens
}

fn initial_state(syntax: &SyntaxReference, theme: &CodeTheme) -> ParserState {
    ParserState {
        parse: ParseState::new(syntax),
        highlight: HighlightState::new(&SyntectHighlighter::new(&theme.syntax), ScopeStack::new()),
    }
}

/// Finds the first name a line declares, such as a function or type name.
fn find_symbol(text: &str, operations: &[(usize, ScopeStackOp)]) -> Option<Symbol> {
    operations.iter().enumerate().find_map(|(index, (start, operation))| {
        let ScopeStackOp::Push(scope) = operation else {
            return None;
        };
        let kind = symbol_kind(*scope)?;
        let end = operations[index + 1..]
            .iter()
            .find(|(offset, operation)| offset > start && matches!(operation, ScopeStackOp::Pop(_)))
            .map_or(text.len(), |(offset, _)| *offset);
        let name = text.get(*start..end)?.trim();
        (!name.is_empty()).then(|| Symbol {
            name: name.to_owned(),
            kind,
        })
    })
}

fn symbol_kind(scope: Scope) -> Option<SymbolKind> {
    static KINDS: LazyLock<Vec<(Scope, SymbolKind)>> = LazyLock::new(|| {
        [
            ("entity.name.function", SymbolKind::Function),
            ("entity.name.class", SymbolKind::Type),
            ("entity.name.struct", SymbolKind::Type),
            ("entity.name.enum", SymbolKind::Type),
            ("entity.name.union", SymbolKind::Type),
            ("entity.name.trait", SymbolKind::Type),
            ("entity.name.interface", SymbolKind::Type),
            ("entity.name.type", SymbolKind::Type),
            ("entity.name.impl", SymbolKind::Type),
            ("entity.name.module", SymbolKind::Module),
            ("entity.name.namespace", SymbolKind::Module),
            ("entity.name.section", SymbolKind::Heading),
        ]
        .into_iter()
        .map(|(name, kind)| (Scope::new(name).expect("scope names are valid"), kind))
        .collect()
    });
    KINDS
        .iter()
        .find(|(prefix, _)| prefix.is_prefix_of(scope))
        .map(|(_, kind)| *kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::document::{Edit, EditKind};
    use crate::editor::test_support::document;
    use crate::theme::{ColorTheme, ThemeKind};

    const NO_LIMIT: Duration = Duration::from_secs(60);

    fn highlighter(file_name: &str) -> Highlighter {
        let theme = ColorTheme::load(ThemeKind::HermuxDark);
        Highlighter::new(detect_syntax(file_name, ""), theme.code)
    }

    fn all_spans(highlighter: &Highlighter, document: &Document) -> Vec<Vec<Span>> {
        (0..document.line_count())
            .map(|line| highlighter.spans(line).to_vec())
            .collect()
    }

    #[test]
    fn common_file_types_have_a_syntax() {
        let names = [
            "main.rs", "app.tsx", "app.ts", "a.jsx", "a.py", "go.go", "Cargo.toml", "a.json", "a.yml",
            "Dockerfile", "a.ps1", "a.css", "a.html", "README.md", "a.cs", "a.kt", "CMakeLists.txt",
        ];
        let plain: Vec<_> = names
            .into_iter()
            .filter(|name| detect_syntax(name, "").name == "Plain Text")
            .collect();
        assert_eq!(plain, Vec::<&str>::new());
    }

    #[test]
    fn ui_toolkit_files_look_like_the_languages_they_are_based_on() {
        let syntax = |name: &str| detect_syntax(name, "").name.as_str();
        assert_eq!(["a.uxml", "a.uss", "a.tss"].map(syntax), ["XML", "CSS", "CSS"]);
    }

    #[test]
    fn keywords_and_strings_use_the_theme_colors() {
        let document = document("fn main() { \"text\"; }");
        let mut highlighter = highlighter("a.rs");
        assert!(!highlighter.advance(&document, NO_LIMIT));
        let colors: Vec<_> = highlighter.spans(0).iter().map(|span| span.color).collect();
        assert!(colors.contains(&theme_color("keyword")));
        assert!(colors.contains(&theme_color("string")));
    }

    fn theme_color(scope: &str) -> Color32 {
        let theme = ColorTheme::load(ThemeKind::HermuxDark).code;
        color_of(SyntectHighlighter::new(&theme.syntax).style_for_stack(&[Scope::new(scope).unwrap()]))
    }

    /// The parts of a line in the colour for what is not valid in the language.
    fn unrecognized(file_name: &str, line: &str) -> Vec<String> {
        let mut highlighter = highlighter(file_name);
        highlighter.advance(&document(line), NO_LIMIT);
        let unrecognized = ColorTheme::load(ThemeKind::HermuxDark).color("editor.foreground");
        let mut start = 0;
        let mut parts = Vec::new();
        for span in highlighter.spans(0) {
            let part = line[start..span.end.min(line.len())].trim();
            if span.color == unrecognized && !part.is_empty() {
                parts.push(part.to_owned());
            }
            start = span.end;
        }
        parts
    }

    #[test]
    fn valid_code_is_never_in_the_color_of_mistakes() {
        for (file_name, line) in [
            ("a.rs", "pub fn text<T: ?Sized>(&self, rope: &Rope) -> Option<&'a str> { self.rope as u8 }"),
            ("a.rs", "    let mut x = vec![Selection::caret(0), MAX]; for a in b { println!(\"{x}\") }"),
            ("a.rs", "pub(crate) struct Point<T> where T: Copy { pub x: f32 }"),
            ("a.rs", "impl<T> Trait for Wrapper<T> { type Item = Box<dyn Fn(u8) -> T>; }"),
            ("a.js", "async function* go({ a, ...b }) { return a?.b instanceof C || typeof d; }"),
            ("a.js", "class A extends B { static get size() { return new Map(this.#x); } }"),
            ("a.ts", "export type Keys<T> = keyof T; declare const a: readonly string[];"),
            ("a.tsx", "const view = <View title=\"x\" onPress={() => go(item)} />;"),
            ("a.py", "from os.path import join as j; x = [a for a in b if a is not None]"),
            ("a.py", "    async def run(self, *args: int) -> Point: match = self.a(b)"),
            ("a.go", "func (d *Document) Text(name string, size MyInt) (Rope, error) { x := d.rope }"),
            ("a.c", "static foo_t *make(size_t n) { retry: return a->b; }"),
            ("a.css", ".a:hover > b { gap: 1px; margin-inline-start: 0; -webkit-app-region: drag; --x: 1 }"),
            ("a.json", "{\"a\": [true, null, 1.5]}"),
            ("a.toml", "[dependencies.serde]"),
            ("a.sql", "SELECT a FROM b WHERE c = 1"),
        ] {
            assert_eq!(unrecognized(file_name, line), Vec::<String>::new(), "{line}");
        }
    }

    #[test]
    fn text_between_tags_is_not_colored_as_code() {
        let line = "const a = <p>Hello big (world)</p>;";
        assert_eq!(unrecognized("a.tsx", line), ["Hello big (world)"]);
    }

    #[test]
    fn editing_gives_the_same_colors_as_parsing_from_scratch() {
        let source = (0..200)
            .map(|index| format!("fn f{index}() {{ let s = \"{index}\"; }}\n"))
            .collect::<String>();
        let mut document = document(&source);
        let mut incremental = highlighter("a.rs");
        incremental.advance(&document, NO_LIMIT);
        let comment_start = document.line_start(70);
        let steps = [
            Edit::new(comment_start..comment_start, "/* open\n"),
            Edit::new(document.line_start(120)..document.line_start(120), "*/\n\n"),
            Edit::new(comment_start..comment_start + 8, ""),
            Edit::new(0..document.line_start(3), "struct New;\n"),
        ];
        for (step, edit) in steps.into_iter().enumerate() {
            document.apply(vec![edit], EditKind::Other, None);
            incremental.apply_changes(&document.take_line_changes());
            while incremental.advance(&document, Duration::ZERO) {}
            let mut fresh = highlighter("a.rs");
            fresh.advance(&document, NO_LIMIT);
            assert!(
                all_spans(&incremental, &document) == all_spans(&fresh, &document),
                "colors differ after step {step}"
            );
        }
    }

    #[test]
    fn declarations_become_symbols() {
        let document = document("struct Point;\nimpl Point {\n    fn new() {}\n}\n");
        let mut highlighter = highlighter("a.rs");
        highlighter.advance(&document, NO_LIMIT);
        let symbols: Vec<_> = highlighter
            .symbols()
            .map(|(line, symbol)| (line, symbol.name.as_str(), symbol.kind))
            .collect();
        assert_eq!(
            symbols,
            [
                (0, "Point", SymbolKind::Type),
                (1, "Point", SymbolKind::Type),
                (2, "new", SymbolKind::Function)
            ]
        );
    }
}
