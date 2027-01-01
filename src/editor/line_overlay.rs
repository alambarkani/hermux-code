use std::borrow::Cow;
use std::ops::Range;

use ropey::Rope;

use super::document::LineChange;
use crate::language::tokens::Token;

/// Something that a language server says about a part of a line.
pub trait LinePart: Clone {
    /// Bytes in the line.
    fn range(&self) -> &Range<usize>;

    /// The same in another place.
    fn at(&self, range: Range<usize>) -> Self;
}

impl LinePart for Token {
    fn range(&self) -> &Range<usize> {
        &self.range
    }

    fn at(&self, range: Range<usize>) -> Self {
        Self { range, kind: self.kind }
    }
}

/// Keeps what a language server has said in place while the text changes, until it reports again.
pub struct LineOverlay<T> {
    /// The text that the parts belong to.
    text: Rope,
    parts: Vec<Vec<T>>,
    /// For each current line, the line in the text above that it was.
    origins: Vec<Option<usize>>,
}

impl<T: LinePart> LineOverlay<T> {
    /// Takes the parts of each line.
    pub fn new(text: Rope, parts: Vec<Vec<T>>) -> Self {
        Self { origins: (0..parts.len()).map(Some).collect(), parts, text }
    }

    /// For parts of an earlier text. They stay in the lines before and after what has changed.
    pub fn for_changed_text(text: Rope, parts: Vec<Vec<T>>, current: &Rope) -> Self {
        if text.is_instance(current) {
            return Self::new(text, parts);
        }
        let (old_count, new_count) = (text.len_lines(), current.len_lines());
        let shorter = old_count.min(new_count);
        let same_before = (0..shorter).take_while(|line| text.line(*line) == current.line(*line)).count();
        let same_after = (1..=shorter - same_before)
            .take_while(|back| text.line(old_count - back) == current.line(new_count - back))
            .count();
        let origins = (0..new_count)
            .map(|line| {
                if line < same_before {
                    Some(line)
                } else {
                    (line >= new_count - same_after).then(|| line + old_count - new_count)
                }
            })
            .collect();
        Self { text, parts, origins }
    }

    /// The text and its parts as they were reported.
    pub fn into_reported(self) -> (Rope, Vec<Vec<T>>) {
        (self.text, self.parts)
    }

    /// The current lines that had parts, with these as they were.
    pub fn occupied_lines(&self) -> impl Iterator<Item = (usize, &[T])> {
        self.origins.iter().enumerate().filter_map(|(line, origin)| {
            let parts = self.parts.get((*origin)?)?;
            (!parts.is_empty()).then_some((line, parts.as_slice()))
        })
    }

    pub fn apply_change(&mut self, change: &LineChange) {
        let first = change.first_line;
        if first >= self.origins.len() {
            return;
        }
        let last = (first + change.removed_lines).min(self.origins.len() - 1);
        let mut replacement = vec![None; change.added_lines + 1];
        // Splitting a line leaves its start in the first and its end in the last of the new lines.
        replacement[change.added_lines] = self.origins[last];
        replacement[0] = self.origins[first];
        self.origins.splice(first..=last, replacement);
    }

    /// What still fits a line. Parts that touch an edit are left out.
    pub fn parts(&self, line: usize, current: &str) -> Vec<T> {
        let Some(origin) = self.origins.get(line).copied().flatten() else {
            return Vec::new();
        };
        let parts = match self.parts.get(origin) {
            Some(parts) if !parts.is_empty() => parts,
            _ => return Vec::new(),
        };
        let original: Cow<str> = self.text.line(origin).into();
        let original = original.trim_end_matches(['\n', '\r']);
        if original == current {
            return parts.clone();
        }
        let mut kept_start = common_length(original.chars(), current.chars());
        if continues_word(original, kept_start) || continues_word(current, kept_start) {
            kept_start = current[..kept_start].trim_end_matches(is_word_character).len();
        }
        let kept_end =
            common_length(original[kept_start..].chars().rev(), current[kept_start..].chars().rev());
        let original_end = original.len() - kept_end;
        let current_end = current.len() - kept_end;
        parts
            .iter()
            .filter_map(|part| {
                let range = part.range();
                if range.end <= kept_start {
                    Some(part.clone())
                } else if range.start >= original_end {
                    let moved = |byte: usize| byte - original_end + current_end;
                    let range = moved(range.start)..moved(range.end);
                    (!continues_word(current, range.start)).then(|| part.at(range))
                } else {
                    None
                }
            })
            .collect()
    }
}

/// The length in bytes of what both have in common at their start.
fn common_length(first: impl Iterator<Item = char>, second: impl Iterator<Item = char>) -> usize {
    first.zip(second).take_while(|(first, second)| first == second).map(|(character, _)| character.len_utf8()).sum()
}

/// Whether a position is in the middle of a word.
fn continues_word(line: &str, position: usize) -> bool {
    line[..position].ends_with(is_word_character) && line[position..].starts_with(is_word_character)
}

fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::tokens::TokenKind;

    /// Classifies each word as a variable.
    fn overlay(text: &str) -> LineOverlay<Token> {
        let lines = text
            .split('\n')
            .map(|line| {
                let starts = line.split(' ').scan(0, |next, word| {
                    let start = *next;
                    *next += word.len() + 1;
                    Some(start..start + word.len())
                });
                starts
                    .filter(|range| !range.is_empty())
                    .map(|range| Token { range, kind: TokenKind::Variable })
                    .collect()
            })
            .collect();
        LineOverlay::new(Rope::from_str(text), lines)
    }

    fn words<'a>(overlay: &LineOverlay<Token>, line: usize, current: &'a str) -> Vec<&'a str> {
        overlay.parts(line, current).into_iter().map(|token| &current[token.range]).collect()
    }

    #[test]
    fn only_the_edited_word_loses_its_token() {
        let overlay = overlay("one two é three");
        assert_eq!(words(&overlay, 0, "one two é three"), ["one", "two", "é", "three"]);
        assert_eq!(words(&overlay, 0, "one twoo é three"), ["one", "é", "three"]);
        assert_eq!(words(&overlay, 0, "one new two é three"), ["one", "two", "é", "three"]);
        assert_eq!(words(&overlay, 0, "one three"), ["one", "three"]);
        assert_eq!(words(&overlay, 0, "xone two é three"), ["two", "é", "three"]);
        assert_eq!(words(&overlay, 0, "one two é threex"), ["one", "two", "é"]);
        assert_eq!(words(&overlay, 0, ""), Vec::<&str>::new());
    }

    #[test]
    fn tokens_move_with_their_lines() {
        let mut overlay = overlay("one two\nthree\nfour");
        overlay.apply_change(&LineChange { first_line: 0, removed_lines: 0, added_lines: 2 });
        assert_eq!(words(&overlay, 0, "one"), ["one"]);
        assert_eq!(words(&overlay, 1, "new"), Vec::<&str>::new());
        assert_eq!(words(&overlay, 2, "two"), ["two"]);
        assert_eq!(words(&overlay, 3, "three"), ["three"]);
        overlay.apply_change(&LineChange { first_line: 0, removed_lines: 3, added_lines: 0 });
        assert_eq!(words(&overlay, 1, "four"), ["four"]);
        assert_eq!(words(&overlay, 9, "none"), Vec::<&str>::new());
    }
}
