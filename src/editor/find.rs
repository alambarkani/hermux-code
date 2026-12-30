use std::ops::Range;

use regex::{Regex, RegexBuilder};

use super::document::{Document, Edit, EditKind};
use super::selection::Selection;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub pattern: String,
    pub matches_case: bool,
    pub whole_word: bool,
    pub is_regex: bool,
}

impl SearchQuery {
    pub fn is_empty(&self) -> bool {
        self.pattern.is_empty()
    }

    /// The regular expression source for this query, shared with workspace search.
    pub fn regex_source(&self) -> String {
        let body = if self.is_regex {
            self.pattern.clone()
        } else {
            regex::escape(&self.pattern)
        };
        if self.whole_word {
            format!(r"\b(?:{body})\b")
        } else {
            body
        }
    }

    pub fn compile(&self) -> Result<Regex, regex::Error> {
        RegexBuilder::new(&self.regex_source())
            .case_insensitive(!self.matches_case)
            .multi_line(true)
            .build()
    }

    /// Expands `$1` style references for regular expressions and keeps plain text literal.
    fn replacement_for(&self, regex: &Regex, matched: &str, replacement: &str) -> String {
        if self.is_regex {
            regex.replace(matched, replacement).into_owned()
        } else {
            replacement.to_owned()
        }
    }

    /// Replaces every match in a text and counts them.
    pub fn replace_all_in(&self, text: &str, replacement: &str) -> Option<(String, usize)> {
        let regex = self.compile().ok()?;
        let count = regex.find_iter(text).filter(|found| !found.is_empty()).count();
        if count == 0 {
            return None;
        }
        let replaced = if self.is_regex {
            regex.replace_all(text, replacement)
        } else {
            regex.replace_all(text, regex::NoExpand(replacement))
        };
        Some((replaced.into_owned(), count))
    }
}

/// The find and replace box of one editor, with the matches in the current text.
#[derive(Default)]
pub struct FindState {
    pub is_open: bool,
    pub shows_replace: bool,
    pub query: SearchQuery,
    pub replacement: String,
    pub wants_focus: bool,
    pub error: Option<String>,
    matches: Vec<Range<usize>>,
    searched: Option<(SearchQuery, u64)>,
}

impl FindState {
    const MAX_MATCHES: usize = 20_000;

    pub fn open(&mut self, document: &Document, with_replace: bool) {
        self.is_open = true;
        self.shows_replace = with_replace;
        self.wants_focus = true;
        let primary = document.primary();
        let selected = document.slice(primary.range());
        if !selected.is_empty() && !selected.contains('\n') {
            self.query.pattern = selected;
        }
    }

    pub fn close(&mut self) {
        self.is_open = false;
    }

    /// Matches as character ranges, or nothing while the box is closed.
    pub fn matches(&self) -> &[Range<usize>] {
        if self.is_open { &self.matches } else { &[] }
    }

    /// Searches again if the query or the text changed.
    pub fn refresh(&mut self, document: &Document) {
        let key = (self.query.clone(), document.revision());
        if !self.is_open || self.searched.as_ref() == Some(&key) {
            return;
        }
        self.searched = Some(key);
        self.matches.clear();
        self.error = None;
        if self.query.is_empty() {
            return;
        }
        match self.query.compile() {
            Ok(regex) => {
                let text = document.text();
                self.matches = regex
                    .find_iter(&text)
                    .filter(|found| !found.is_empty())
                    .take(Self::MAX_MATCHES)
                    .map(|found| {
                        document.rope().byte_to_char(found.start())
                            ..document.rope().byte_to_char(found.end())
                    })
                    .collect();
            }
            Err(_) => self.error = Some("Invalid regular expression".to_owned()),
        }
    }

    /// Position of the selected match, counted from one.
    pub fn current_index(&self, document: &Document) -> Option<usize> {
        let selected = document.primary().range();
        self.matches
            .iter()
            .position(|found| *found == selected)
            .map(|index| index + 1)
    }

    pub fn go_to_match(&mut self, document: &mut Document, forward: bool) {
        self.refresh(document);
        let primary = document.primary();
        let target = if forward {
            self.matches
                .iter()
                .find(|found| found.start >= primary.end() && **found != primary.range())
                .or(self.matches.first())
        } else {
            self.matches
                .iter()
                .rev()
                .find(|found| found.end <= primary.start() && **found != primary.range())
                .or(self.matches.last())
        };
        if let Some(found) = target {
            document.set_selection(Selection::new(found.start, found.end));
        }
    }

    /// Replaces the selected match and moves on, or just selects the next match.
    pub fn replace_current(&mut self, document: &mut Document) {
        self.refresh(document);
        let selected = document.primary().range();
        if let (true, Ok(regex)) = (self.matches.contains(&selected), self.query.compile()) {
            let matched = document.slice(selected.clone());
            let replacement = self.query.replacement_for(&regex, &matched, &self.replacement);
            document.apply(vec![Edit::new(selected, replacement)], EditKind::Other, None);
        }
        self.go_to_match(document, true);
    }

    pub fn replace_all(&mut self, document: &mut Document) -> usize {
        self.refresh(document);
        let Ok(regex) = self.query.compile() else {
            return 0;
        };
        let edits: Vec<Edit> = self
            .matches
            .iter()
            .map(|found| {
                let matched = document.slice(found.clone());
                let replacement = self.query.replacement_for(&regex, &matched, &self.replacement);
                Edit::new(found.clone(), replacement)
            })
            .collect();
        let count = edits.len();
        let caret = Selection::caret(document.primary().head);
        document.apply(edits, EditKind::Other, Some(vec![caret]));
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::document;

    fn find(pattern: &str, configure: impl Fn(&mut SearchQuery)) -> FindState {
        let mut query = SearchQuery {
            pattern: pattern.to_owned(),
            ..SearchQuery::default()
        };
        configure(&mut query);
        FindState {
            is_open: true,
            query,
            ..FindState::default()
        }
    }

    #[test]
    fn matches_are_character_ranges_and_respect_the_options() {
        let document = document("é Foo food foo");
        let mut plain = find("foo", |_| {});
        plain.refresh(&document);
        assert_eq!(plain.matches(), [2..5, 6..9, 11..14]);
        let mut strict = find("foo", |query| {
            query.matches_case = true;
            query.whole_word = true;
        });
        strict.refresh(&document);
        assert_eq!(strict.matches(), std::slice::from_ref(&(11..14)));
    }

    #[test]
    fn next_and_previous_wrap_around() {
        let mut document = document("a b a");
        let mut state = find("a", |_| {});
        let mut visited = Vec::new();
        for forward in [true, true, true, false] {
            state.go_to_match(&mut document, forward);
            visited.push(document.primary().start());
        }
        assert_eq!(visited, [0, 4, 0, 4]);
    }

    #[test]
    fn replacing_expands_groups_only_for_regular_expressions() {
        let mut document = document("a1 b2");
        let mut state = find(r"([a-z])(\d)", |query| query.is_regex = true);
        state.replacement = "$2$1".to_owned();
        assert_eq!(state.replace_all(&mut document), 2);
        assert_eq!(document.text(), "1a 2b");
        let mut literal = find("1a", |_| {});
        literal.replacement = "$1".to_owned();
        literal.replace_all(&mut document);
        assert_eq!(document.text(), "$1 2b");
    }
}
