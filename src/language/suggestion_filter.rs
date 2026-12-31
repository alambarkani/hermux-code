use std::cmp::Reverse;

use super::suggestions::Suggestion;
use crate::fuzzy::fuzzy_match;

/// A suggestion that fits what has been typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestionMatch {
    pub index: usize,
    /// Characters of the label to highlight.
    pub positions: Vec<usize>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Closeness {
    SameStart,
    SameStartInOtherCase,
    Scattered(Reverse<i32>),
}

/// The best comes first. Equally close ones keep the order of the language server.
pub fn matching_suggestions<'a>(
    suggestions: &[Suggestion],
    typed_text: impl Fn(&Suggestion) -> &'a str,
) -> Vec<SuggestionMatch> {
    let mut matches: Vec<_> = suggestions
        .iter()
        .enumerate()
        .filter_map(|(index, suggestion)| {
            let typed = typed_text(suggestion);
            let closeness = closeness(typed, &suggestion.filter_text)?;
            let positions = fuzzy_match(typed, &suggestion.label).map(|found| found.positions).unwrap_or_default();
            Some((closeness, &suggestion.sort_text, SuggestionMatch { index, positions }))
        })
        .collect();
    matches.sort_by(|(closeness, order, _), (other_closeness, other_order, _)| {
        closeness.cmp(other_closeness).then_with(|| order.cmp(other_order))
    });
    matches.into_iter().map(|(_, _, found)| found).collect()
}

fn closeness(typed: &str, candidate: &str) -> Option<Closeness> {
    if candidate.starts_with(typed) {
        return Some(Closeness::SameStart);
    }
    let mut lowercase = candidate.chars().flat_map(char::to_lowercase);
    if typed.chars().flat_map(char::to_lowercase).all(|wanted| lowercase.next() == Some(wanted)) {
        return Some(Closeness::SameStartInOtherCase);
    }
    fuzzy_match(typed, candidate).map(|found| Closeness::Scattered(Reverse(found.score)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::suggestions::{SuggestionDetails, SuggestionKind};

    fn suggestion(label: &str, sort_text: &str) -> Suggestion {
        Suggestion {
            label: label.to_owned(),
            origin: String::new(),
            signature: String::new(),
            kind: SuggestionKind::Other,
            filter_text: label.to_owned(),
            sort_text: sort_text.to_owned(),
            inserted: label.to_owned(),
            is_snippet: false,
            replaced: None,
            details: SuggestionDetails::default(),
            handle: None,
        }
    }

    #[test]
    fn close_matches_come_before_the_order_of_the_server() {
        let suggestions =
            [suggestion("get_map", "1"), suggestion("Map", "2"), suggestion("map_b", "4"), suggestion("map_a", "3"), suggestion("other", "0")];
        let labels = |typed: &str| -> Vec<&str> {
            matching_suggestions(&suggestions, |_| typed)
                .into_iter()
                .map(|found| suggestions[found.index].label.as_str())
                .collect()
        };
        assert_eq!(labels("map"), ["map_a", "map_b", "Map", "get_map"]);
        assert_eq!(labels(""), ["other", "get_map", "Map", "map_a", "map_b"]);
        assert!(labels("xyz").is_empty());
    }
}
