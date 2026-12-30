use std::collections::BTreeSet;
use std::ops::Range;

use super::document::{Document, Edit, EditKind};
use super::movement::is_word_char;
use super::selection::Selection;

/// What pressing Tab inserts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indentation {
    pub uses_spaces: bool,
    pub width: usize,
}

impl Indentation {
    pub fn unit(&self) -> String {
        if self.uses_spaces {
            " ".repeat(self.width)
        } else {
            "\t".to_owned()
        }
    }

    /// Guesses from the first indented lines, so existing files keep their own style.
    pub fn detect(document: &Document, fallback: Self) -> Self {
        const LINES_TO_CHECK: usize = 2000;
        let mut previous_width = 0usize;
        let mut votes = [0usize; 9];
        let mut tab_lines = 0usize;
        for line in 0..document.line_count().min(LINES_TO_CHECK) {
            let indentation = document.indentation(line);
            if indentation.contains('\t') {
                tab_lines += 1;
                continue;
            }
            if document.line_length(line) == indentation.len() {
                continue;
            }
            let step = indentation.len().abs_diff(previous_width);
            previous_width = indentation.len();
            if (2..=8).contains(&step) {
                votes[step] += 1;
            }
        }
        let space_lines: usize = votes.iter().sum();
        if tab_lines > space_lines {
            return Self {
                uses_spaces: false,
                ..fallback
            };
        }
        let best = (2..=8).rev().max_by_key(|width| votes[*width]);
        match best {
            Some(width) if votes[width] > 0 => Self {
                uses_spaces: true,
                width,
            },
            _ => fallback,
        }
    }
}

const PAIRS: [(char, char); 6] = [
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('"', '"'),
    ('\'', '\''),
    ('`', '`'),
];

fn closing_for(opening: char) -> Option<char> {
    PAIRS
        .iter()
        .find(|(open, _)| *open == opening)
        .map(|(_, close)| *close)
}

fn is_closing(character: char) -> bool {
    PAIRS.iter().any(|(_, close)| *close == character)
}

impl Document {
    /// Replaces every selection with the same text, for example a paste.
    pub fn insert(&mut self, text: &str) {
        self.replace_selections(EditKind::Other, |_, _| text.to_owned());
    }

    /// Pastes one line into each cursor when the counts match, as VS Code does.
    pub fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
        let cursor_count = self.selections().len();
        if cursor_count > 1 && lines.len() == cursor_count {
            self.replace_selections(EditKind::Other, |_, index| lines[index].to_owned());
        } else {
            self.insert(&text);
        }
    }

    /// Types one character, closing or skipping brackets and quotes where that helps.
    pub fn type_char(&mut self, typed: char) {
        let skips_existing = is_closing(typed)
            && self.selections().iter().all(|selection| {
                selection.is_caret() && self.char_at(selection.head) == Some(typed)
            });
        if skips_existing {
            let moved = self
                .selections()
                .iter()
                .map(|selection| Selection::caret(selection.head + 1))
                .collect();
            self.set_selections(moved);
            return;
        }
        let Some(closing) = closing_for(typed) else {
            self.replace_selections(EditKind::Typing, |_, _| typed.to_string());
            return;
        };
        if self.selections().iter().all(|selection| !selection.is_caret()) {
            self.surround_selections(typed, closing);
        } else if self.selections().iter().all(|selection| self.accepts_pair(selection, typed)) {
            self.insert_pair(typed, closing);
        } else {
            self.replace_selections(EditKind::Typing, |_, _| typed.to_string());
        }
    }

    fn accepts_pair(&self, selection: &Selection, typed: char) -> bool {
        let next = self.char_at(selection.head);
        let previous = selection.head.checked_sub(1).and_then(|at| self.char_at(at));
        let is_quote = closing_for(typed) == Some(typed);
        let room_after = next.is_none_or(|c| c.is_whitespace() || is_closing(c) || matches!(c, ',' | ';' | ':'));
        // An apostrophe inside a word or a repeated quote is not the start of a string.
        let quote_starts_text = !is_quote || previous.is_none_or(|c| !is_word_char(c) && c != typed);
        room_after && quote_starts_text
    }

    fn insert_pair(&mut self, opening: char, closing: char) {
        self.replace_selections(EditKind::Typing, |_, _| format!("{opening}{closing}"));
        let inside = self
            .selections()
            .iter()
            .map(|selection| Selection::caret(selection.head - 1))
            .collect();
        self.set_selections(inside);
        self.break_undo_group();
    }

    fn surround_selections(&mut self, opening: char, closing: char) {
        let selections = self.sorted_selections();
        let edits = selections
            .iter()
            .map(|selection| {
                let inner = self.slice(selection.range());
                Edit::new(selection.range(), format!("{opening}{inner}{closing}"))
            })
            .collect();
        let after = selections
            .iter()
            .enumerate()
            .map(|(index, selection)| {
                let shift = 2 * index + 1;
                Selection::new(selection.anchor + shift, selection.head + shift)
            })
            .collect();
        self.apply(edits, EditKind::Other, Some(after));
    }

    /// Breaks the line, keeping the indentation and opening up a block between brackets.
    pub fn insert_newline(&mut self, indentation: Indentation) {
        let mut carets_back = Vec::new();
        let texts: Vec<String> = self
            .sorted_selections()
            .iter()
            .map(|selection| {
                let (line, column) = self.line_and_column(selection.start());
                let current: String = self.indentation(line).chars().take(column).collect();
                let before = selection.start().checked_sub(1).and_then(|at| self.char_at(at));
                let after = self.char_at(selection.end());
                let opens_block = matches!(before, Some('{' | '[' | '(' | ':'));
                let closes_block = before.and_then(closing_for).is_some_and(|close| Some(close) == after)
                    && matches!(after, Some('}' | ']' | ')'));
                let inner = if opens_block { indentation.unit() } else { String::new() };
                let tail = if closes_block { format!("\n{current}") } else { String::new() };
                carets_back.push(tail.chars().count());
                format!("\n{current}{inner}{tail}")
            })
            .collect();
        self.replace_selections(EditKind::Other, |_, index| texts[index].clone());
        let moved = self
            .sorted_selections()
            .iter()
            .zip(carets_back)
            .map(|(selection, back)| Selection::caret(selection.head - back))
            .collect();
        self.set_selections(moved);
    }

    pub fn backspace(&mut self, indentation: Indentation) {
        self.delete(|document, selection| {
            let head = selection.head;
            let (line, column) = document.line_and_column(head);
            let before: String = document.line_text(line).chars().take(column).collect();
            if indentation.uses_spaces && column > 0 && before.chars().all(|c| c == ' ') {
                let extra = match column % indentation.width {
                    0 => indentation.width,
                    remainder => remainder,
                };
                return head - extra..head;
            }
            let previous = head.checked_sub(1).and_then(|at| document.char_at(at));
            let sits_in_empty_pair = previous
                .and_then(closing_for)
                .is_some_and(|closing| document.char_at(head) == Some(closing));
            let end = if sits_in_empty_pair { head + 1 } else { head };
            head.saturating_sub(1)..end
        });
    }

    pub fn delete_forward(&mut self) {
        self.delete(|document, selection| {
            selection.head..(selection.head + 1).min(document.rope().len_chars())
        });
    }

    pub fn delete_word_left(&mut self) {
        self.delete(|document, selection| document.word_left(selection.head)..selection.head);
    }

    pub fn delete_word_right(&mut self) {
        self.delete(|document, selection| selection.head..document.word_right(selection.head));
    }

    fn delete(&mut self, range_at_caret: impl Fn(&Self, &Selection) -> Range<usize>) {
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for selection in self.sorted_selections() {
            let mut range = if selection.is_caret() {
                range_at_caret(self, &selection)
            } else {
                selection.range()
            };
            if let Some(previous) = ranges.last() {
                range.start = range.start.max(previous.end);
                range.end = range.end.max(range.start);
            }
            ranges.push(range);
        }
        let mut removed = 0;
        let after = ranges
            .iter()
            .map(|range| {
                let caret = Selection::caret(range.start - removed);
                removed += range.len();
                caret
            })
            .collect();
        let edits = ranges.into_iter().map(|range| Edit::new(range, "")).collect();
        self.apply(edits, EditKind::Deleting, Some(after));
    }

    /// The selected text, or whole lines for cursors without a selection.
    pub fn copy_text(&self) -> String {
        let selections = self.sorted_selections();
        if selections.iter().all(Selection::is_caret) {
            return self
                .selected_lines()
                .into_iter()
                .map(|line| format!("{}\n", self.line_text(line)))
                .collect();
        }
        selections
            .iter()
            .filter(|selection| !selection.is_caret())
            .map(|selection| self.slice(selection.range()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn cut_text(&mut self) -> String {
        let text = self.copy_text();
        if self.selections().iter().all(Selection::is_caret) {
            self.delete_lines();
        } else {
            self.delete(|_, selection| selection.range());
        }
        text
    }

    pub fn indent(&mut self, indentation: Indentation) {
        let spans_lines = self
            .selections()
            .iter()
            .any(|selection| self.line_of(selection.start()) != self.line_of(selection.end()));
        if spans_lines {
            self.indent_lines(indentation);
            return;
        }
        let columns: Vec<usize> = self
            .sorted_selections()
            .iter()
            .map(|selection| self.line_and_column(selection.start()).1)
            .collect();
        self.replace_selections(EditKind::Other, |_, index| {
            if indentation.uses_spaces {
                " ".repeat(indentation.width - columns[index] % indentation.width)
            } else {
                "\t".to_owned()
            }
        });
    }

    pub fn indent_lines(&mut self, indentation: Indentation) {
        self.edit_line_starts(|_, _| Some((0, indentation.unit())));
    }

    pub fn outdent(&mut self, indentation: Indentation) {
        self.edit_line_starts(|document, line| {
            let current = document.indentation(line);
            let removed = if current.starts_with('\t') {
                1
            } else {
                current.chars().take_while(|c| *c == ' ').count().min(indentation.width)
            };
            (removed > 0).then(|| (removed, String::new()))
        });
    }

    /// Adds or removes a line comment on every selected line that has text.
    pub fn toggle_line_comment(&mut self, prefix: &str) {
        let lines: Vec<usize> = self
            .selected_lines()
            .into_iter()
            .filter(|line| !self.line_text(*line).trim().is_empty())
            .collect();
        if lines.is_empty() {
            return;
        }
        let is_commented = |line: &usize| self.line_text(*line).trim_start().starts_with(prefix);
        let all_commented = lines.iter().all(is_commented);
        let column = lines
            .iter()
            .map(|line| self.indentation(*line).chars().count())
            .min()
            .unwrap_or(0);
        let edits: Vec<Edit> = lines
            .iter()
            .map(|line| {
                let start = self.line_start(*line);
                if !all_commented {
                    return Edit::new(start + column..start + column, format!("{prefix} "));
                }
                let from = start + self.indentation(*line).chars().count();
                let mut to = from + prefix.chars().count();
                if self.char_at(to) == Some(' ') {
                    to += 1;
                }
                Edit::new(from..to, "")
            })
            .collect();
        self.apply_keeping_selections(edits);
    }

    pub fn delete_lines(&mut self) {
        let mut after = Vec::new();
        let mut removed = 0;
        let edits = self
            .selected_line_blocks()
            .into_iter()
            .map(|block| {
                let is_last = block.end == self.line_count();
                let mut start = self.line_start(block.start);
                let end = self.line_start(block.end);
                if is_last && start > 0 {
                    start -= 1;
                }
                after.push(Selection::caret(start - removed));
                removed += end - start;
                Edit::new(start..end, "")
            })
            .collect();
        self.apply(edits, EditKind::Other, Some(after));
    }

    /// Copies the selected lines below themselves and moves the cursors into the copy.
    pub fn duplicate_lines(&mut self) {
        let mut edits = Vec::new();
        let mut copies: Vec<(Range<usize>, usize)> = Vec::new();
        let mut shift = 0;
        for block in self.selected_line_blocks() {
            let end = self.line_end(block.end - 1);
            let text = format!("\n{}", self.slice(self.line_start(block.start)..end));
            shift += text.chars().count();
            copies.push((block, shift));
            edits.push(Edit::new(end..end, text));
        }
        let after = self
            .selections()
            .iter()
            .map(|selection| {
                let line = self.line_of(selection.start());
                let shift = copies
                    .iter()
                    .find(|(block, _)| block.contains(&line))
                    .map_or(0, |(_, shift)| *shift);
                Selection::new(selection.anchor + shift, selection.head + shift)
            })
            .collect();
        self.apply(edits, EditKind::Other, Some(after));
    }

    pub fn move_lines(&mut self, up: bool) {
        let blocks = self.selected_line_blocks();
        let hits_edge = blocks.iter().any(|block| {
            if up { block.start == 0 } else { block.end == self.line_count() }
        });
        if hits_edge {
            return;
        }
        let mut edits = Vec::new();
        let mut moves: Vec<(Range<usize>, isize)> = Vec::new();
        for block in &blocks {
            let (first, last) = if up {
                (block.start - 1, block.end - 1)
            } else {
                (block.start, block.end)
            };
            let mut lines: Vec<String> = (first..=last).map(|line| self.line_text(line)).collect();
            let neighbour = if up { &lines[0] } else { &lines[lines.len() - 1] };
            let distance = neighbour.chars().count() as isize + 1;
            moves.push((block.clone(), if up { -distance } else { distance }));
            if up { lines.rotate_left(1) } else { lines.rotate_right(1) }
            edits.push(Edit::new(self.line_start(first)..self.line_end(last), lines.join("\n")));
        }
        let after = self
            .selections()
            .iter()
            .map(|selection| {
                let line = self.line_of(selection.start());
                let shift = moves
                    .iter()
                    .find(|(block, _)| block.contains(&line))
                    .map_or(0, |(_, shift)| *shift);
                Selection::new(
                    selection.anchor.saturating_add_signed(shift),
                    selection.head.saturating_add_signed(shift),
                )
            })
            .collect();
        self.apply(edits, EditKind::Other, Some(after));
    }

    pub fn insert_line_below(&mut self, indentation: Indentation) {
        let ends = self
            .selected_lines()
            .into_iter()
            .map(|line| Selection::caret(self.line_end(line)))
            .collect();
        self.set_selections(ends);
        self.insert_newline(indentation);
    }

    fn sorted_selections(&self) -> Vec<Selection> {
        let mut selections = self.selections().to_vec();
        selections.sort_by_key(Selection::start);
        selections
    }

    fn replace_selections(&mut self, kind: EditKind, text: impl Fn(&Selection, usize) -> String) {
        let mut shift = 0isize;
        let mut after = Vec::new();
        let edits = self
            .sorted_selections()
            .iter()
            .enumerate()
            .map(|(index, selection)| {
                let text = text(selection, index);
                let length = text.chars().count();
                let start = selection.start().saturating_add_signed(shift);
                after.push(Selection::caret(start + length));
                shift += length as isize - selection.range().len() as isize;
                Edit::new(selection.range(), text)
            })
            .collect();
        self.apply(edits, kind, Some(after));
    }

    /// Lines touched by a selection. A selection ending at a line start does not include it.
    fn selected_lines(&self) -> BTreeSet<usize> {
        self.selections()
            .iter()
            .flat_map(|selection| {
                let first = self.line_of(selection.start());
                let (last, column) = self.line_and_column(selection.end());
                let last = if column == 0 && last > first { last - 1 } else { last };
                first..=last
            })
            .collect()
    }

    fn selected_line_blocks(&self) -> Vec<Range<usize>> {
        let mut blocks: Vec<Range<usize>> = Vec::new();
        for line in self.selected_lines() {
            match blocks.last_mut() {
                Some(block) if block.end == line => block.end += 1,
                _ => blocks.push(line..line + 1),
            }
        }
        blocks
    }

    /// Replaces the first characters of each selected line. The closure returns how many
    /// characters to remove and what to put there.
    fn edit_line_starts(&mut self, change: impl Fn(&Self, usize) -> Option<(usize, String)>) {
        let edits = self
            .selected_lines()
            .into_iter()
            .filter(|line| self.line_length(*line) > 0)
            .filter_map(|line| {
                let start = self.line_start(line);
                change(self, line).map(|(removed, text)| Edit::new(start..start + removed, text))
            })
            .collect();
        self.apply_keeping_selections(edits);
    }

    pub fn apply_keeping_selections(&mut self, edits: Vec<Edit>) {
        let after = self
            .selections()
            .iter()
            .map(|selection| {
                Selection::new(
                    shifted_offset(selection.anchor, &edits),
                    shifted_offset(selection.head, &edits),
                )
            })
            .collect();
        self.apply(edits, EditKind::Other, Some(after));
    }
}

/// Where an offset ends up once the edits are applied.
fn shifted_offset(offset: usize, edits: &[Edit]) -> usize {
    edits
        .iter()
        .filter(|edit| edit.range.start <= offset)
        .fold(offset, |shifted, edit| {
            let removed_before = edit.range.end.min(offset) - edit.range.start;
            shifted + edit.text.chars().count() - removed_before
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::document;

    const FOUR_SPACES: Indentation = Indentation {
        uses_spaces: true,
        width: 4,
    };

    #[test]
    fn typing_brackets_closes_skips_and_deletes_pairs() {
        let mut document = document("");
        document.type_char('(');
        assert_eq!((document.text().as_str(), document.primary().head), ("()", 1));
        document.type_char(')');
        assert_eq!((document.text().as_str(), document.primary().head), ("()", 2));
        document.set_selection(Selection::caret(1));
        document.backspace(FOUR_SPACES);
        assert_eq!(document.text(), "");
    }

    #[test]
    fn apostrophes_inside_words_are_not_paired() {
        let mut document = document("don");
        document.set_selection(Selection::caret(3));
        document.type_char('\'');
        assert_eq!(document.text(), "don'");
    }

    #[test]
    fn typing_a_bracket_surrounds_the_selection() {
        let mut document = document("one two");
        document.set_selections(vec![Selection::new(0, 3), Selection::new(4, 7)]);
        document.type_char('[');
        assert_eq!(document.text(), "[one] [two]");
        assert_eq!(document.copy_text(), "one\ntwo");
    }

    #[test]
    fn newline_between_braces_opens_an_indented_block() {
        let mut document = document("    if x {}");
        document.set_selection(Selection::caret(10));
        document.insert_newline(FOUR_SPACES);
        assert_eq!(document.text(), "    if x {\n        \n    }");
        assert_eq!(document.line_and_column(document.primary().head), (1, 8));
    }

    #[test]
    fn several_cursors_type_and_delete_together() {
        let mut document = document("a\nb\nc");
        document.set_selections(vec![Selection::caret(1), Selection::caret(3), Selection::caret(5)]);
        document.type_char('!');
        assert_eq!(document.text(), "a!\nb!\nc!");
        document.backspace(FOUR_SPACES);
        assert_eq!(document.text(), "a\nb\nc");
        document.paste("1\n2\n3\n");
        assert_eq!(document.text(), "a1\nb2\nc3");
    }

    #[test]
    fn backspace_in_leading_spaces_removes_one_level() {
        let mut document = document("      x");
        document.set_selection(Selection::caret(6));
        document.backspace(FOUR_SPACES);
        assert_eq!(document.text(), "    x");
    }

    #[test]
    fn comments_toggle_at_the_shallowest_indentation() {
        let mut document = document("  a\n\n    b\n");
        document.select_all();
        document.toggle_line_comment("//");
        assert_eq!(document.text(), "  // a\n\n  //   b\n");
        document.toggle_line_comment("//");
        assert_eq!(document.text(), "  a\n\n    b\n");
    }

    #[test]
    fn indent_and_outdent_move_whole_lines_and_keep_the_selection() {
        let mut document = document("one\ntwo");
        document.select_all();
        document.indent(FOUR_SPACES);
        assert_eq!(document.text(), "    one\n    two");
        document.outdent(FOUR_SPACES);
        assert_eq!(document.text(), "one\ntwo");
        assert_eq!(document.primary().range(), 0..7);
    }

    #[test]
    fn lines_move_duplicate_and_delete() {
        let mut document = document("one\ntwo\nthree");
        document.set_selection(Selection::caret(5));
        document.move_lines(true);
        assert_eq!((document.text().as_str(), document.primary().head), ("two\none\nthree", 1));
        document.move_lines(false);
        assert_eq!((document.text().as_str(), document.primary().head), ("one\ntwo\nthree", 5));
        document.duplicate_lines();
        assert_eq!((document.text().as_str(), document.primary().head), ("one\ntwo\ntwo\nthree", 9));
        document.delete_lines();
        assert_eq!(document.text(), "one\ntwo\nthree");
        document.set_selection(Selection::caret(9));
        document.cut_text();
        assert_eq!(document.text(), "one\ntwo");
    }

    #[test]
    fn indentation_is_detected_from_the_file() {
        let fallback = FOUR_SPACES;
        let two = document("a\n  b\n    c\n  d\n");
        let tabs = document("a\n\tb\n\t\tc\n");
        let empty = document("a\nb\n");
        assert_eq!(Indentation::detect(&two, fallback).width, 2);
        assert!(!Indentation::detect(&tabs, fallback).uses_spaces);
        assert_eq!(Indentation::detect(&empty, fallback), fallback);
    }
}
