use std::borrow::Cow;

use ropey::Rope;

use super::document::LineChange;
use crate::language::tokens::{DocumentTokens, Token};

/// Keeps the tokens of a language server in place while the text changes, until new ones arrive.
pub struct TokenOverlay {
    /// The text that the tokens belong to.
    text: Rope,
    tokens: Vec<Vec<Token>>,
    /// For each current line, the line in the text above that it was.
    origins: Vec<Option<usize>>,
}

impl TokenOverlay {
    pub fn new(tokens: DocumentTokens) -> Self {
        Self {
            origins: (0..tokens.lines.len()).map(Some).collect(),
            tokens: tokens.lines,
            text: tokens.text,
        }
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

    /// The tokens that still fit a line. Those that touch an edited part are left out.
    pub fn tokens(&self, line: usize, current: &str) -> Vec<Token> {
        let Some(origin) = self.origins.get(line).copied().flatten() else {
            return Vec::new();
        };
        let tokens = &self.tokens[origin];
        let original: Cow<str> = self.text.line(origin).into();
        let original = original.trim_end_matches(['\n', '\r']);
        if original == current {
            return tokens.clone();
        }
        let mut kept_start = common_length(original.chars(), current.chars());
        if continues_word(original, kept_start) || continues_word(current, kept_start) {
            kept_start = current[..kept_start].trim_end_matches(is_word_character).len();
        }
        let kept_end =
            common_length(original[kept_start..].chars().rev(), current[kept_start..].chars().rev());
        let original_end = original.len() - kept_end;
        let current_end = current.len() - kept_end;
        tokens
            .iter()
            .filter_map(|token| {
                if token.range.end <= kept_start {
                    Some(token.clone())
                } else if token.range.start >= original_end {
                    let moved = |byte: usize| byte - original_end + current_end;
                    let range = moved(token.range.start)..moved(token.range.end);
                    (!continues_word(current, range.start)).then_some(Token { range, kind: token.kind })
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
    fn overlay(text: &str) -> TokenOverlay {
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
        TokenOverlay::new(DocumentTokens { path: "a".into(), text: Rope::from_str(text), lines })
    }

    fn words<'a>(overlay: &TokenOverlay, line: usize, current: &'a str) -> Vec<&'a str> {
        overlay.tokens(line, current).into_iter().map(|token| &current[token.range]).collect()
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
