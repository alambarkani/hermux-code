/// A fuzzy match: higher scores are better, positions are character indices to highlight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    pub positions: Vec<usize>,
}

const CONSECUTIVE_BONUS: i32 = 12;
const WORD_START_BONUS: i32 = 10;
const FILE_NAME_BONUS: i32 = 8;
const GAP_PENALTY_LIMIT: usize = 6;

/// Matches the query characters in order, ignoring case and spaces in the query.
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyMatch> {
    let needle: Vec<char> = query
        .chars()
        .filter(|character| !character.is_whitespace())
        .map(normalize)
        .collect();
    if needle.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            positions: Vec::new(),
        });
    }
    let original: Vec<char> = candidate.chars().collect();
    let haystack: Vec<char> = original.iter().copied().map(normalize).collect();
    let name_start = haystack
        .iter()
        .rposition(|character| *character == '/')
        .map_or(0, |slash| slash + 1);

    let from_name = match_from(&needle, &haystack, &original, name_start, name_start);
    let from_anywhere = match_from(&needle, &haystack, &original, 0, name_start);
    [from_name, from_anywhere]
        .into_iter()
        .flatten()
        .max_by_key(|found| found.score)
}

fn normalize(character: char) -> char {
    match character {
        '\\' => '/',
        other => other.to_lowercase().next().unwrap_or(other),
    }
}

fn match_from(
    needle: &[char],
    haystack: &[char],
    original: &[char],
    from: usize,
    name_start: usize,
) -> Option<FuzzyMatch> {
    let mut positions = Vec::with_capacity(needle.len());
    let mut score = 0;
    let mut cursor = from;
    for wanted in needle {
        let first = (cursor..haystack.len()).find(|at| haystack[*at] == *wanted)?;
        let continues = positions.last().is_some_and(|last| last + 1 == first);
        let position = if continues {
            first
        } else {
            // A later word start reads as a better match than the first loose letter.
            (first..haystack.len())
                .find(|at| haystack[*at] == *wanted && is_word_start(original, *at))
                .filter(|at| can_finish(needle, positions.len() + 1, haystack, at + 1))
                .unwrap_or(first)
        };
        if positions.last().is_some_and(|last| last + 1 == position) {
            score += CONSECUTIVE_BONUS;
        } else if !positions.is_empty() {
            score -= (position - cursor).min(GAP_PENALTY_LIMIT) as i32;
        }
        if is_word_start(original, position) {
            score += WORD_START_BONUS;
        }
        if position >= name_start {
            score += FILE_NAME_BONUS;
        }
        positions.push(position);
        cursor = position + 1;
    }
    score -= (haystack.len() / 8) as i32;
    Some(FuzzyMatch { score, positions })
}

fn can_finish(needle: &[char], matched: usize, haystack: &[char], from: usize) -> bool {
    let mut remaining = haystack[from..].iter();
    needle[matched..]
        .iter()
        .all(|wanted| remaining.any(|candidate| candidate == wanted))
}

fn is_word_start(text: &[char], position: usize) -> bool {
    let Some(previous) = position.checked_sub(1).map(|before| text[before]) else {
        return true;
    };
    !previous.is_alphanumeric() || (previous.is_lowercase() && text[position].is_uppercase())
}

/// Scores all candidates and returns their indices, best first.
pub fn rank<'a>(
    query: &str,
    candidates: impl Iterator<Item = &'a str>,
    limit: usize,
) -> Vec<(usize, FuzzyMatch)> {
    let mut found: Vec<(usize, FuzzyMatch)> = candidates
        .enumerate()
        .filter_map(|(index, candidate)| Some((index, fuzzy_match(query, candidate)?)))
        .collect();
    found.sort_by(|(first_index, first), (second_index, second)| {
        second.score.cmp(&first.score).then(first_index.cmp(second_index))
    });
    found.truncate(limit);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best<'a>(query: &str, candidates: &[&'a str]) -> Vec<&'a str> {
        rank(query, candidates.iter().copied(), 10)
            .into_iter()
            .map(|(index, _)| candidates[index])
            .collect()
    }

    #[test]
    fn file_names_beat_folder_names() {
        assert_eq!(
            best("main", &["main/other/file.rs", "src/main.rs", "src/domain.rs"])[0],
            "src/main.rs"
        );
    }

    #[test]
    fn initials_match_words_and_missing_letters_reject() {
        assert_eq!(best("gotl", &["Go to Line", "Git Pull"]), ["Go to Line"]);
        assert!(fuzzy_match("xyz", "abc").is_none());
    }

    #[test]
    fn positions_point_at_the_matched_letters() {
        assert_eq!(fuzzy_match("os", "Open Settings").unwrap().positions, [0, 5]);
    }
}
