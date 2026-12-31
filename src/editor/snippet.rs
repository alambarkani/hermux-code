use std::collections::VecDeque;
use std::iter::Peekable;
use std::ops::Range;
use std::str::Chars;

use super::document::Document;
use super::selection::Selection;

/// Text with places to fill in, written like `area(${1:width})$0`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snippet {
    pub text: String,
    /// Characters in the text, in the order in which to visit them. There is always one.
    pub stops: Vec<Range<usize>>,
}

impl Snippet {
    pub fn plain(text: String) -> Self {
        let end = text.chars().count();
        Self { text, stops: std::iter::once(end..end).collect() }
    }

    pub fn parse(source: &str) -> Self {
        let mut parser = Parser { source: source.chars().peekable(), text: String::new(), length: 0, stops: Vec::new() };
        while parser.source.peek().is_some() {
            parser.read_until(None);
        }
        let mut stops = parser.stops;
        // The stop with the number zero is where the cursor ends up.
        stops.sort_by_key(|(number, _)| if *number == 0 { u32::MAX } else { *number });
        stops.dedup_by_key(|(number, _)| *number);
        let end = parser.length;
        if stops.last().is_none_or(|(number, _)| *number != 0) {
            stops.push((0, end..end));
        }
        Self { text: parser.text, stops: stops.into_iter().map(|(_, range)| range).collect() }
    }
}

struct Parser<'a> {
    source: Peekable<Chars<'a>>,
    text: String,
    length: usize,
    stops: Vec<(u32, Range<usize>)>,
}

impl Parser<'_> {
    fn push(&mut self, character: char) {
        self.text.push(character);
        self.length += 1;
    }

    /// Reads up to and including the closing sign, or to the end.
    fn read_until(&mut self, closing: Option<char>) {
        while let Some(character) = self.source.next() {
            match character {
                '\\' => {
                    let escaped = self.source.next_if(|next| matches!(next, '$' | '}' | '\\' | ',' | '|'));
                    self.push(escaped.unwrap_or('\\'));
                }
                '$' => self.read_stop(),
                _ if Some(character) == closing => return,
                _ => self.push(character),
            }
        }
    }

    fn read_stop(&mut self) {
        let is_braced = self.source.next_if_eq(&'{').is_some();
        let mut name = String::new();
        while let Some(character) = self.source.next_if(|next| next.is_ascii_alphanumeric() || *next == '_') {
            name.push(character);
        }
        let start = self.length;
        if is_braced {
            match self.source.next() {
                Some(':') => self.read_until(Some('}')),
                Some('|') => self.read_first_choice(),
                _ => {}
            }
        } else if name.is_empty() {
            self.push('$');
        }
        // Names instead of numbers are variables of other editors, of which only the default is used.
        if let Ok(number) = name.parse() {
            self.stops.push((number, start..self.length));
        }
    }

    fn read_first_choice(&mut self) {
        let mut is_first = true;
        while let Some(character) = self.source.next() {
            match character {
                '|' => {
                    self.source.next_if_eq(&'}');
                    return;
                }
                ',' => is_first = false,
                _ if is_first => self.push(character),
                _ => {}
            }
        }
    }
}

/// The places of an inserted snippet that are still to be visited.
pub struct SnippetStops {
    current: Range<usize>,
    next: VecDeque<Range<usize>>,
    /// From when the current stop was entered. Everything typed since then belongs to it.
    document_length: usize,
}

impl SnippetStops {
    /// Takes the offset of the inserted text. `None` if there is only one place.
    pub fn new(start: usize, stops: &[Range<usize>], document: &Document) -> Option<Self> {
        let mut stops = stops.iter().map(|stop| stop.start + start..stop.end + start);
        let current = stops.next()?;
        let next: VecDeque<_> = stops.collect();
        (!next.is_empty()).then(|| Self { current, next, document_length: document.rope().len_chars() })
    }

    /// The next place, or `None` if there is none or the cursor has left the current one.
    pub fn advance(&mut self, document: &Document) -> Option<Selection> {
        let growth = document.rope().len_chars() as isize - self.document_length as isize;
        let current_end = self.current.end.checked_add_signed(growth)?;
        let cursor = document.primary();
        if cursor.start() < self.current.start || cursor.end() > current_end {
            return None;
        }
        // A place inside of the current one is gone once that has been typed over.
        let current = self.current.clone();
        self.next.retain(|stop| growth == 0 || stop.end <= current.start || stop.start >= current.end);
        for stop in self.next.iter_mut().filter(|stop| stop.start >= current.end) {
            *stop = stop.start.checked_add_signed(growth)?..stop.end.checked_add_signed(growth)?;
        }
        self.current = self.next.pop_front()?;
        self.document_length = document.rope().len_chars();
        Some(Selection::new(self.current.start, self.current.end))
    }

    pub fn is_finished(&self) -> bool {
        self.next.is_empty()
    }

    /// Follows a change of the length in front of the snippet.
    pub fn shift(&mut self, difference: isize) {
        for stop in self.next.iter_mut().chain([&mut self.current]) {
            stop.start = stop.start.saturating_add_signed(difference);
            stop.end = stop.end.saturating_add_signed(difference);
        }
        self.document_length = self.document_length.saturating_add_signed(difference);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::document;

    fn parsed(source: &str) -> (String, Vec<String>) {
        let snippet = Snippet::parse(source);
        let characters: Vec<char> = snippet.text.chars().collect();
        let stops = snippet.stops.iter().map(|stop| characters[stop.clone()].iter().collect()).collect();
        (snippet.text, stops)
    }

    #[test]
    fn snippets_have_their_places_in_the_order_of_their_numbers() {
        let expect = |source: &str, text: &str, stops: &[&str]| {
            assert_eq!(parsed(source), (text.to_owned(), stops.iter().map(|stop| (*stop).to_owned()).collect()));
        };
        expect("area(${1:é}, ${2:more})$0", "area(é, more)", &["é", "more", ""]);
        expect("${2:b} ${1:a}", "b a", &["a", "b", ""]);
        expect("if ${1:x ${2:y}} {\n$0\n}", "if x y {\n\n}", &["x y", "y", ""]);
        expect(r"\$1 \} \\ \n $", r"$1 } \ \n $", &[""]);
        expect("${1|one,two|} $1 ${TM_NAME:none}", "one  none", &["one", ""]);
        expect("${1:open", "open", &["open", ""]);
    }

    #[test]
    fn places_move_along_with_what_is_typed() {
        let snippet = Snippet::parse("f(${1:a}, ${2:b})$0");
        let mut document = document("  f(a, b)");
        let mut stops = SnippetStops::new(2, &snippet.stops, &document).unwrap();
        document.set_selection(Selection::new(4, 5));
        document.insert("long");
        assert_eq!(stops.advance(&document), Some(Selection::new(10, 11)));
        document.set_selection(Selection::new(10, 11));
        document.insert("");
        assert!(!stops.is_finished());
        assert_eq!(stops.advance(&document), Some(Selection::caret(11)));
        assert!(stops.is_finished());
        document.set_selection(Selection::caret(0));
        assert_eq!(stops.advance(&document), None);
    }
}
