use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use syntect::parsing::SyntaxReference;

use super::document::Document;
use super::editing::Indentation;
use super::highlighter::{Highlighter, Span, Symbol, detect_syntax};
use super::line_overlay::LineOverlay;
use super::problem_overlay::ProblemOverlay;
use super::recolored_spans::RecoloredSpans;
use crate::git::line_diff::{LineMarker, line_markers};
use crate::language::problems::{FileProblems, Problem, Severity};
use crate::language::tokens::{DocumentTokens, Token};
use crate::theme::CodeTheme;

const HIGHLIGHT_BUDGET: Duration = Duration::from_millis(5);
/// Comparing larger files with their committed version after every edit would slow down typing.
const MAX_LINES_FOR_MARKERS: usize = 20_000;

pub type BufferId = u64;

/// An open document together with everything derived from its text.
pub struct Buffer {
    pub id: BufferId,
    pub document: Document,
    pub highlighter: Highlighter,
    pub indentation: Indentation,
    /// The file changed on disk while there were unsaved edits.
    pub has_disk_conflict: bool,
    /// The text that could not be written the last time it was tried.
    pub unsavable_revision: Option<u64>,
    /// The user knows that auto save cannot store the text in the encoding of the file.
    pub is_unencodable_reported: bool,
    /// What a language server says about the text, which counts more than its syntax.
    token_overlay: Option<LineOverlay<Token>>,
    token_revision: u64,
    problem_overlay: Option<ProblemOverlay>,
    problems_version: u64,
    last_edit: Instant,
    seen_revision: u64,
    markers: Vec<LineMarker>,
    markers_key: Option<(u64, u64)>,
}

impl Buffer {
    pub fn new(id: BufferId, document: Document, theme: Arc<CodeTheme>, indentation: Indentation) -> Self {
        let syntax = detect_syntax(&document.title(), &document.line_text(0));
        Self {
            id,
            highlighter: Highlighter::new(syntax, theme),
            indentation,
            has_disk_conflict: false,
            unsavable_revision: None,
            is_unencodable_reported: false,
            token_overlay: None,
            token_revision: 0,
            problem_overlay: None,
            problems_version: 0,
            last_edit: Instant::now(),
            seen_revision: document.revision(),
            markers: Vec::new(),
            markers_key: None,
            document,
        }
    }

    /// Chooses the syntax again, for example after saving under a new name.
    pub fn redetect_syntax(&mut self, theme: Arc<CodeTheme>) {
        let syntax = detect_syntax(&self.document.title(), &self.document.line_text(0));
        if syntax.name != self.highlighter.syntax_name() {
            self.set_syntax(syntax, theme);
        }
    }

    pub fn set_syntax(&mut self, syntax: &'static SyntaxReference, theme: Arc<CodeTheme>) {
        self.highlighter = Highlighter::new(syntax, theme);
        self.clear_tokens();
    }

    /// Ignores tokens for an earlier text. The server sends new ones once it knows the changes.
    pub fn set_tokens(&mut self, tokens: DocumentTokens) {
        self.apply_line_changes();
        if tokens.text.is_instance(self.document.rope()) {
            self.token_overlay = Some(LineOverlay::new(tokens.text, tokens.lines));
            self.token_revision += 1;
        }
    }

    /// Uses tokens from before the file was closed. They stay in all lines that are still the same.
    pub fn restore_tokens(&mut self, tokens: DocumentTokens) {
        self.apply_line_changes();
        let overlay = LineOverlay::for_changed_text(tokens.text, tokens.lines, self.document.rope());
        self.token_overlay = Some(overlay);
        self.token_revision += 1;
    }

    pub fn take_tokens(&mut self) -> Option<DocumentTokens> {
        let path = self.document.path()?.to_path_buf();
        let (text, lines) = self.token_overlay.take()?.into_reported();
        self.token_revision += 1;
        Some(DocumentTokens { path, text, lines })
    }

    pub fn clear_tokens(&mut self) {
        self.token_overlay = None;
        self.token_revision += 1;
    }

    /// Tells which report of a language server the problems are from.
    pub fn problems_version(&self) -> u64 {
        self.problems_version
    }

    pub fn set_problems(&mut self, version: u64, problems: Option<&FileProblems>) {
        self.apply_line_changes();
        self.problems_version = version;
        self.problem_overlay = problems.map(|file| ProblemOverlay::new(file, self.document.rope()));
    }

    /// The bytes with problems in a line.
    pub fn problems_in_line(&self, line: usize) -> Vec<(Range<usize>, &Problem)> {
        let overlay = self.problem_overlay.as_ref();
        overlay.map_or_else(Vec::new, |overlay| overlay.in_line(line, &self.document.line_text(line)))
    }

    /// Where problems start, from the top of the file.
    pub fn problems(&self) -> Vec<(usize, &Problem)> {
        let mut found: Vec<(usize, &Problem)> = Vec::new();
        for (line, _) in self.problem_lines() {
            let text = self.document.line_text(line);
            let mut parts = self.problems_in_line(line);
            parts.sort_by_key(|(range, _)| range.start);
            for (range, problem) in parts {
                if !found.iter().any(|(_, known)| std::ptr::eq(*known, problem)) {
                    let column = text[..range.start].chars().count();
                    found.push((self.document.line_start(line) + column, problem));
                }
            }
        }
        found
    }

    pub fn problem_lines(&self) -> impl Iterator<Item = (usize, Severity)> {
        self.problem_overlay.iter().flat_map(ProblemOverlay::lines)
    }

    /// The colours of a line.
    pub fn spans(&self, line: usize) -> Cow<'_, [Span]> {
        let spans = self.highlighter.spans(line);
        let tokens = self
            .token_overlay
            .as_ref()
            .map_or_else(Vec::new, |overlay| overlay.parts(line, &self.document.line_text(line)));
        if tokens.is_empty() {
            Cow::Borrowed(spans)
        } else {
            Cow::Owned(RecoloredSpans::with_tokens(spans.to_vec(), &tokens, self.highlighter.theme()))
        }
    }

    /// Changes whenever the colours of any line do.
    pub fn color_revision(&self) -> u64 {
        self.highlighter.revision() + self.token_revision
    }

    fn apply_line_changes(&mut self) {
        let changes = self.document.take_line_changes();
        self.highlighter.apply_changes(&changes);
        if let Some(overlay) = &mut self.token_overlay {
            changes.iter().for_each(|change| overlay.apply_change(change));
        }
        if let Some(overlay) = &mut self.problem_overlay {
            changes.iter().for_each(|change| overlay.apply_change(change));
        }
    }

    /// Brings the colours up to date with the text. Returns whether work is left.
    pub fn update_highlighting(&mut self) -> bool {
        if self.document.revision() != self.seen_revision {
            self.seen_revision = self.document.revision();
            self.last_edit = Instant::now();
        }
        self.apply_line_changes();
        self.highlighter.advance(&self.document, HIGHLIGHT_BUDGET)
    }

    pub fn time_since_edit(&self) -> Duration {
        self.last_edit.elapsed()
    }

    /// Compares the text with the committed version, if either has changed.
    pub fn update_markers(&mut self, original: Option<&str>, original_revision: u64) {
        let key = (self.document.revision(), original_revision);
        if self.markers_key == Some(key) {
            return;
        }
        self.markers_key = Some(key);
        self.markers = match original {
            Some(original) if self.document.line_count() <= MAX_LINES_FOR_MARKERS => {
                line_markers(original, &self.document.text())
            }
            _ => Vec::new(),
        };
    }

    pub fn markers(&self) -> &[LineMarker] {
        &self.markers
    }

    /// The declarations around a line, outermost first, judged by their indentation.
    pub fn enclosing_symbols(&self, line: usize) -> Vec<(usize, Symbol)> {
        let mut enclosing: Vec<(usize, usize, Symbol)> = Vec::new();
        for (symbol_line, symbol) in self.highlighter.symbols() {
            if symbol_line > line {
                break;
            }
            let depth = self.document.indentation(symbol_line).chars().count();
            enclosing.retain(|(_, other_depth, _)| *other_depth < depth);
            enclosing.push((symbol_line, depth, symbol.clone()));
        }
        enclosing
            .into_iter()
            .map(|(symbol_line, _, symbol)| (symbol_line, symbol))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::document::{Edit, EditKind};
    use crate::editor::test_support::document;
    use crate::language::tokens::{Token, TokenKind};
    use crate::theme::{ColorTheme, ThemeKind};

    #[test]
    fn enclosing_symbols_follow_the_indentation() {
        let mut document = document("struct A;\nimpl B {\n    fn one() {}\n    fn two() {\n        1\n    }\n}\n");
        document.set_path("a.rs".into());
        let theme = ColorTheme::load(ThemeKind::HermuxDark).code;
        let indentation = Indentation { uses_spaces: true, width: 4 };
        let mut buffer = Buffer::new(1, document, theme, indentation);
        while buffer.update_highlighting() {}
        let names: Vec<_> = buffer
            .enclosing_symbols(4)
            .into_iter()
            .map(|(_, symbol)| symbol.name)
            .collect();
        assert_eq!(names, ["B", "two"]);
    }

    #[test]
    fn tokens_count_more_than_the_syntax_and_only_fit_their_own_text() {
        let theme = ColorTheme::load(ThemeKind::HermuxDark).code;
        let color = |kind| theme.kind_color(kind).unwrap();
        let mut document = document("lett a = 1;\n");
        document.set_path("a.rs".into());
        let mut buffer = Buffer::new(1, document, Arc::clone(&theme), Indentation { uses_spaces: true, width: 4 });
        let tokens = |buffer: &Buffer| DocumentTokens {
            path: "a.rs".into(),
            text: buffer.document.rope().clone(),
            lines: vec![vec![Token { range: 0..4, kind: TokenKind::Unrecognized }], vec![]],
        };
        while buffer.update_highlighting() {}
        assert_eq!(buffer.spans(0)[0].color, color(TokenKind::Variable));
        let outdated = tokens(&buffer);
        buffer.set_tokens(outdated.clone());
        assert_eq!(buffer.spans(0)[0].color, color(TokenKind::Unrecognized));

        buffer.document.apply(vec![Edit::new(0..0, "\n")], EditKind::Other, None);
        buffer.set_tokens(outdated);
        while buffer.update_highlighting() {}
        assert_eq!(buffer.spans(1)[0].color, color(TokenKind::Unrecognized));
        buffer.clear_tokens();
        assert_eq!(buffer.spans(1)[0].color, color(TokenKind::Variable));
    }
}
