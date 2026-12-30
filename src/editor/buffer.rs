use std::sync::Arc;
use std::time::{Duration, Instant};

use syntect::highlighting::Theme;
use syntect::parsing::SyntaxReference;

use super::document::Document;
use super::editing::Indentation;
use super::highlighter::{Highlighter, Symbol, detect_syntax};
use crate::git::line_diff::{LineMarker, line_markers};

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
    last_edit: Instant,
    seen_revision: u64,
    markers: Vec<LineMarker>,
    markers_key: Option<(u64, u64)>,
}

impl Buffer {
    pub fn new(id: BufferId, document: Document, theme: Arc<Theme>, indentation: Indentation) -> Self {
        let syntax = detect_syntax(&document.title(), &document.line_text(0));
        Self {
            id,
            highlighter: Highlighter::new(syntax, theme),
            indentation,
            has_disk_conflict: false,
            unsavable_revision: None,
            last_edit: Instant::now(),
            seen_revision: document.revision(),
            markers: Vec::new(),
            markers_key: None,
            document,
        }
    }

    /// Chooses the syntax again, for example after saving under a new name.
    pub fn redetect_syntax(&mut self, theme: Arc<Theme>) {
        let syntax = detect_syntax(&self.document.title(), &self.document.line_text(0));
        if syntax.name != self.highlighter.syntax_name() {
            self.set_syntax(syntax, theme);
        }
    }

    pub fn set_syntax(&mut self, syntax: &'static SyntaxReference, theme: Arc<Theme>) {
        self.highlighter = Highlighter::new(syntax, theme);
    }

    /// Brings the colours up to date with the text. Returns whether work is left.
    pub fn update_highlighting(&mut self) -> bool {
        if self.document.revision() != self.seen_revision {
            self.seen_revision = self.document.revision();
            self.last_edit = Instant::now();
        }
        let changes = self.document.take_line_changes();
        self.highlighter.apply_changes(&changes);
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
    use crate::editor::test_support::document;
    use crate::theme::{ColorTheme, ThemeKind};

    #[test]
    fn enclosing_symbols_follow_the_indentation() {
        let mut document = document("struct A;\nimpl B {\n    fn one() {}\n    fn two() {\n        1\n    }\n}\n");
        document.set_path("a.rs".into());
        let theme = ColorTheme::load(ThemeKind::HermuxDark).syntax;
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
}
