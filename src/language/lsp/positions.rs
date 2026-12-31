use ropey::Rope;
use serde::{Deserialize, Serialize};

use crate::language::text::TextPosition;

/// A position as the protocol counts it: characters are UTF-16 units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LspPosition {
    pub line: usize,
    pub character: usize,
}

/// Converts positions in a text. The protocol only ends lines at line breaks, while the editor
/// also ends them at rarer characters such as form feeds.
pub struct PositionConverter<'a> {
    text: &'a Rope,
    line_starts: Vec<usize>,
}

impl<'a> PositionConverter<'a> {
    pub fn new(text: &'a Rope) -> Self {
        let breaks = text.chars().enumerate().filter(|(_, character)| *character == '\n');
        let line_starts = std::iter::once(0).chain(breaks.map(|(offset, _)| offset + 1)).collect();
        Self { text, line_starts }
    }

    pub fn to_lsp(&self, position: TextPosition) -> Option<LspPosition> {
        let line_start = self.text.try_line_to_char(position.line).ok()?;
        let offset = line_start + position.column;
        if offset > self.text.len_chars() {
            return None;
        }
        let line = self.line_starts.partition_point(|start| *start <= offset) - 1;
        let character = self.text.slice(self.line_starts[line]..offset).len_utf16_cu();
        Some(LspPosition { line, character })
    }

    /// Characters behind the end of a line mean its end, as the protocol demands.
    pub fn to_editor(&self, position: LspPosition) -> Option<TextPosition> {
        let offset = if position.line == self.line_starts.len() {
            self.text.len_chars()
        } else {
            let start = *self.line_starts.get(position.line)?;
            let next_line = self.line_starts.get(position.line + 1);
            let end = next_line.map_or(self.text.len_chars(), |next| next - 1);
            let line = self.text.slice(start..end);
            start + line.utf16_cu_to_char(position.character.min(line.len_utf16_cu()))
        };
        let line = self.text.char_to_line(offset);
        Some(TextPosition { line, column: offset - self.text.line_to_char(line) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize, column: usize) -> TextPosition {
        TextPosition { line, column }
    }

    fn lsp(line: usize, character: usize) -> LspPosition {
        LspPosition { line, character }
    }

    #[test]
    fn wide_characters_count_as_two_units() {
        let text = Rope::from_str("a\n😀é x\n");
        let converter = PositionConverter::new(&text);
        assert_eq!(converter.to_lsp(at(1, 3)), Some(lsp(1, 4)));
        assert_eq!(converter.to_editor(lsp(1, 4)), Some(at(1, 3)));
    }

    #[test]
    fn only_line_breaks_end_lines_for_the_protocol() {
        let text = Rope::from_str("a\u{c}b\nc");
        let converter = PositionConverter::new(&text);
        let editor_line = text.char_to_line(4);
        assert_eq!(converter.to_lsp(at(editor_line, 0)), Some(lsp(1, 0)));
        assert_eq!(converter.to_editor(lsp(1, 1)), Some(at(editor_line, 1)));
    }

    #[test]
    fn positions_outside_of_the_text() {
        let text = Rope::from_str("ab\nc");
        let converter = PositionConverter::new(&text);
        assert_eq!(converter.to_editor(lsp(0, 99)), Some(at(0, 2)));
        assert_eq!(converter.to_editor(lsp(2, 0)), Some(at(1, 1)));
        assert_eq!(converter.to_editor(lsp(3, 0)), None);
        assert_eq!(converter.to_lsp(at(9, 0)), None);
    }
}
