use super::document::Document;
use super::row_map::RowMap;
use super::selection::Selection;

/// Where a cursor key moves the cursors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    Up(usize),
    Down(usize),
    DocumentStart,
    DocumentEnd,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Space,
    Word,
    Punctuation,
    LineBreak,
}

fn classify(character: char) -> CharClass {
    match character {
        '\n' => CharClass::LineBreak,
        c if c.is_whitespace() => CharClass::Space,
        c if is_word_char(c) => CharClass::Word,
        _ => CharClass::Punctuation,
    }
}

pub fn is_word_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

impl Document {
    /// Moves along the rows on the screen, of which a long line can have several.
    pub fn move_cursors(&mut self, motion: Motion, extend: bool, rows: &RowMap) {
        let moved = self
            .selections()
            .iter()
            .map(|selection| self.move_selection(selection, motion, extend, rows))
            .collect();
        self.break_undo_group();
        self.set_selections(moved);
    }

    fn move_selection(&self, selection: &Selection, motion: Motion, extend: bool, rows: &RowMap) -> Selection {
        let head = selection.head;
        let collapses = !extend && !selection.is_caret();
        let target = match motion {
            Motion::Left if collapses => selection.start(),
            Motion::Right if collapses => selection.end(),
            Motion::Left => head.saturating_sub(1),
            Motion::Right => (head + 1).min(self.rope().len_chars()),
            Motion::WordLeft => self.word_left(head),
            Motion::WordRight => self.word_right(head),
            Motion::LineStart => self.row_start(head, rows),
            Motion::LineEnd => self.row_end(head, rows),
            Motion::DocumentStart => 0,
            Motion::DocumentEnd => self.rope().len_chars(),
            Motion::Up(count) => return self.move_vertically(selection, count, true, extend, rows),
            Motion::Down(count) => return self.move_vertically(selection, count, false, extend, rows),
        };
        selection.moved_to(target, extend)
    }

    fn move_vertically(
        &self,
        selection: &Selection,
        count: usize,
        up: bool,
        extend: bool,
        rows: &RowMap,
    ) -> Selection {
        let row = rows.row_at(self, selection.head);
        let preferred = selection.preferred_column.unwrap_or_else(|| {
            let (_, column) = self.line_and_column(selection.head);
            let row = rows.row(self, row);
            row.indent + column - row.columns.start
        });
        let last_row = rows.row_count() - 1;
        let head = if up && row == 0 {
            0
        } else if !up && row == last_row {
            self.rope().len_chars()
        } else {
            let target = if up { row.saturating_sub(count) } else { (row + count).min(last_row) };
            let target = rows.row(self, target);
            let column = target.columns.start + preferred.saturating_sub(target.indent);
            self.offset_at(target.line, column.min(target.last_cursor_column()))
        };
        Selection {
            preferred_column: Some(preferred),
            ..selection.moved_to(head, extend)
        }
    }

    /// The start of the row, and from there the start of the line.
    fn row_start(&self, offset: usize, rows: &RowMap) -> usize {
        let row = rows.row(self, rows.row_at(self, offset));
        let start = self.line_start(row.line) + row.columns.start;
        if row.index > 0 && offset > start { start } else { self.smart_line_start(offset) }
    }

    /// The end of the row, and from there the end of the line.
    fn row_end(&self, offset: usize, rows: &RowMap) -> usize {
        let row = rows.row(self, rows.row_at(self, offset));
        let end = self.line_start(row.line) + row.last_cursor_column();
        if offset < end { end } else { self.line_end(row.line) }
    }

    /// Toggles between the first non-blank character and the real start of the line.
    fn smart_line_start(&self, offset: usize) -> usize {
        let line = self.line_of(offset);
        let start = self.line_start(line);
        let first_text = start + self.indentation(line).chars().count();
        if offset == first_text { start } else { first_text }
    }

    pub fn indentation(&self, line: usize) -> String {
        self.line_text(line)
            .chars()
            .take_while(|character| matches!(character, ' ' | '\t'))
            .collect()
    }

    pub fn word_left(&self, offset: usize) -> usize {
        let mut position = offset;
        let class_before = |position: usize| self.char_at(position - 1).map(classify);
        while position > 0 && class_before(position) == Some(CharClass::Space) {
            position -= 1;
        }
        if position == 0 {
            return 0;
        }
        let class = class_before(position);
        if class == Some(CharClass::LineBreak) {
            return if position == offset { position - 1 } else { position };
        }
        while position > 0 && class_before(position) == class {
            position -= 1;
        }
        position
    }

    pub fn word_right(&self, offset: usize) -> usize {
        let class_at = |position: usize| self.char_at(position).map(classify);
        let mut position = offset;
        while class_at(position) == Some(CharClass::Space) {
            position += 1;
        }
        match class_at(position) {
            None => position,
            Some(CharClass::LineBreak) if position > offset => position,
            Some(CharClass::LineBreak) => position + 1,
            class => {
                while class_at(position) == class {
                    position += 1;
                }
                position
            }
        }
    }

    /// The word, space run or punctuation run around an offset, as selected by a double click.
    pub fn word_at(&self, offset: usize) -> Selection {
        let class_at = |position: usize| self.char_at(position).map(classify);
        let after = class_at(offset);
        let before = offset.checked_sub(1).and_then(class_at);
        let prefers_before = after != Some(CharClass::Word) && before == Some(CharClass::Word)
            || matches!(after, None | Some(CharClass::LineBreak));
        let class = if prefers_before { before } else { after };
        if matches!(class, None | Some(CharClass::LineBreak)) {
            return Selection::caret(offset);
        }
        let (mut start, mut end) = (offset, offset);
        while start > 0 && class_at(start - 1) == class {
            start -= 1;
        }
        while class_at(end) == class {
            end += 1;
        }
        Selection::new(start, end)
    }

    /// Selects a whole line including its line break.
    pub fn line_selection(&self, line: usize) -> Selection {
        Selection::new(self.line_start(line), self.line_start(line + 1))
    }

    pub fn select_all(&mut self) {
        self.set_selection(Selection::new(0, self.rope().len_chars()));
    }

    /// Adds it in the next line, even if a long line has more rows in between.
    pub fn add_cursor_vertically(&mut self, up: bool) {
        let mut selections = self.selections().to_vec();
        let edge = if up {
            selections.iter().min_by_key(|selection| selection.head)
        } else {
            selections.iter().max_by_key(|selection| selection.head)
        };
        let edge = *edge.expect("a document always has at least one cursor");
        let lines = RowMap::unwrapped(self.line_count());
        selections.push(self.move_vertically(&edge, 1, up, false, &lines));
        self.set_selections(selections);
    }

    /// Selects the word under the cursor first, then adds the next place with the same text.
    pub fn select_next_occurrence(&mut self) {
        let primary = self.primary();
        if primary.is_caret() {
            let mut selections = self.selections().to_vec();
            selections.pop();
            selections.push(self.word_at(primary.head));
            self.set_selections(selections);
            return;
        }
        let needle = self.slice(primary.range());
        let taken: Vec<_> = self.selections().iter().map(Selection::range).collect();
        let occurrences = self.occurrences_of(&needle);
        let next = occurrences
            .iter()
            .filter(|start| **start >= primary.end())
            .chain(occurrences.iter())
            .map(|start| Selection::new(*start, *start + primary.range().len()))
            .find(|candidate| !taken.contains(&candidate.range()));
        if let Some(next) = next {
            let mut selections = self.selections().to_vec();
            selections.push(next);
            self.set_selections(selections);
        }
    }

    pub fn select_all_occurrences(&mut self) {
        if self.primary().is_caret() {
            self.set_selection(self.word_at(self.primary().head));
        }
        let range = self.primary().range();
        let needle = self.slice(range.clone());
        let selections = self
            .occurrences_of(&needle)
            .into_iter()
            .map(|start| Selection::new(start, start + range.len()))
            .collect();
        self.set_selections(selections);
    }

    fn occurrences_of(&self, needle: &str) -> Vec<usize> {
        if needle.is_empty() {
            return Vec::new();
        }
        self.text()
            .match_indices(needle)
            .map(|(byte, _)| self.rope().byte_to_char(byte))
            .collect()
    }

    /// The bracket next to the cursor and its partner.
    pub fn matching_brackets(&self) -> Option<(usize, usize)> {
        const SCAN_LIMIT: usize = 100_000;
        let head = self.primary().head;
        [Some(head), head.checked_sub(1)]
            .into_iter()
            .flatten()
            .find_map(|position| {
                let bracket = self.char_at(position)?;
                let (partner, forward) = bracket_partner(bracket)?;
                let mut depth = 0usize;
                for distance in 1..SCAN_LIMIT {
                    let candidate = if forward {
                        position + distance
                    } else {
                        position.checked_sub(distance)?
                    };
                    match self.char_at(candidate)? {
                        c if c == bracket => depth += 1,
                        c if c == partner && depth == 0 => return Some((position, candidate)),
                        c if c == partner => depth -= 1,
                        _ => {}
                    }
                }
                None
            })
    }
}

fn bracket_partner(bracket: char) -> Option<(char, bool)> {
    Some(match bracket {
        '(' => (')', true),
        '[' => (']', true),
        '{' => ('}', true),
        ')' => ('(', false),
        ']' => ('[', false),
        '}' => ('{', false),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::line_wrap::WrapSize;
    use crate::editor::test_support::document;

    #[test]
    fn word_motion_stops_at_words_punctuation_and_line_ends() {
        let document = document("let foo_bar = 1;\n  next");
        let mut stops = vec![0];
        while *stops.last().unwrap() < document.rope().len_chars() {
            stops.push(document.word_right(*stops.last().unwrap()));
        }
        assert_eq!(stops, [0, 3, 11, 13, 15, 16, 17, 23]);
        assert_eq!(document.word_left(23), 19);
        assert_eq!(document.word_left(19), 17);
        assert_eq!(document.word_left(17), 16);
    }

    #[test]
    fn vertical_motion_remembers_the_column() {
        let mut document = document("long line\nx\nlong line");
        let rows = RowMap::unwrapped(3);
        document.set_selection(Selection::caret(7));
        document.move_cursors(Motion::Down(1), false, &rows);
        assert_eq!(document.primary().head, 11);
        document.move_cursors(Motion::Down(1), false, &rows);
        assert_eq!(document.line_and_column(document.primary().head), (2, 7));
    }

    #[test]
    fn home_toggles_between_text_and_line_start() {
        let mut document = document("    text");
        let rows = RowMap::unwrapped(1);
        document.set_selection(Selection::caret(8));
        document.move_cursors(Motion::LineStart, false, &rows);
        assert_eq!(document.primary().head, 4);
        document.move_cursors(Motion::LineStart, false, &rows);
        assert_eq!(document.primary().head, 0);
    }

    #[test]
    fn cursors_move_through_the_rows_of_wrapped_lines() {
        let mut document = document("  one two three four\nend");
        let mut rows = RowMap::default();
        rows.update(&document, Some(WrapSize { row_width: 10, tab_width: 4 }), &mut |_| 1.0);
        let moved_to = |document: &mut Document, motion| {
            document.move_cursors(motion, false, &rows);
            document.primary().head
        };
        // The rows are "  one two ", "  three " and "  four", where the later ones are only drawn indented.
        document.set_selection(Selection::caret(8));
        assert_eq!(moved_to(&mut document, Motion::Down(1)), 15);
        assert_eq!(moved_to(&mut document, Motion::Down(1)), 20);
        assert_eq!(moved_to(&mut document, Motion::Down(1)), 24);
        assert_eq!(moved_to(&mut document, Motion::Up(3)), 8);
        assert_eq!(moved_to(&mut document, Motion::LineEnd), 9);
        assert_eq!(moved_to(&mut document, Motion::LineEnd), 20);
        document.set_selection(Selection::caret(13));
        assert_eq!(moved_to(&mut document, Motion::LineStart), 10);
        assert_eq!(moved_to(&mut document, Motion::LineStart), 2);
    }

    #[test]
    fn next_occurrence_selects_the_word_then_adds_matches_and_wraps() {
        let mut document = document("foo bar foo baz foo");
        document.set_selection(Selection::caret(9));
        for _ in 0..4 {
            document.select_next_occurrence();
        }
        let mut ranges: Vec<_> = document.selections().iter().map(Selection::range).collect();
        ranges.sort_by_key(|range| range.start);
        assert_eq!(ranges, [0..3, 8..11, 16..19]);
    }

    #[test]
    fn brackets_match_across_nesting() {
        let mut document = document("a(b[c](d))");
        document.set_selection(Selection::caret(1));
        assert_eq!(document.matching_brackets(), Some((1, 9)));
        document.set_selection(Selection::caret(10));
        assert_eq!(document.matching_brackets(), Some((9, 1)));
    }
}
