use std::ops::Range;

use ropey::Rope;

use super::document::LineChange;
use super::line_overlay::{LineOverlay, LinePart};
use crate::language::problems::{FileProblems, Problem, Severity};

/// Keeps problems in place while the text changes, until the language server reports again.
pub struct ProblemOverlay {
    problems: Vec<Problem>,
    parts: LineOverlay<ProblemPart>,
}

/// The part of a problem that is in one line.
#[derive(Clone)]
struct ProblemPart {
    range: Range<usize>,
    problem: usize,
}

impl LinePart for ProblemPart {
    fn range(&self) -> &Range<usize> {
        &self.range
    }

    fn at(&self, range: Range<usize>) -> Self {
        Self { range, problem: self.problem }
    }
}

impl ProblemOverlay {
    /// The text may have changed since the server has looked at it.
    pub fn new(file: &FileProblems, current: &Rope) -> Self {
        let mut lines: Vec<Vec<ProblemPart>> = vec![Vec::new(); file.text.len_lines()];
        for (index, problem) in file.problems.iter().enumerate() {
            for line in problem.start.line..=problem.end.line.min(lines.len() - 1) {
                let text = file.text.line(line).to_string();
                let text = text.trim_end_matches(['\n', '\r']);
                let byte = |column: usize| text.char_indices().nth(column).map_or(text.len(), |(byte, _)| byte);
                let start = if line == problem.start.line { byte(problem.start.column) } else { 0 };
                let end = if line == problem.end.line { byte(problem.end.column) } else { text.len() };
                if start < end {
                    lines[line].push(ProblemPart { range: start..end, problem: index });
                }
            }
        }
        let parts = LineOverlay::for_changed_text(file.text.clone(), lines, current);
        Self { problems: file.problems.clone(), parts }
    }

    pub fn apply_change(&mut self, change: &LineChange) {
        self.parts.apply_change(change);
    }

    /// The bytes with problems in a line.
    pub fn in_line(&self, line: usize, current: &str) -> Vec<(Range<usize>, &Problem)> {
        let parts = self.parts.parts(line, current).into_iter();
        parts.map(|part| (part.range, &self.problems[part.problem])).collect()
    }

    /// Lines that had problems, without looking at whether these are still there.
    pub fn lines(&self) -> impl Iterator<Item = (usize, Severity)> {
        self.parts.occupied_lines().filter_map(|(line, parts)| {
            let severity = parts.iter().map(|part| self.problems[part.problem].severity).min()?;
            Some((line, severity))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::text::TextPosition;

    type Place = (usize, usize);

    fn overlay(text: &str, ranges: &[(Place, Place)], current: &str) -> ProblemOverlay {
        let at = |(line, column): Place| TextPosition { line, column };
        let problems = ranges.iter().map(|(start, end)| Problem {
            start: at(*start),
            end: at(*end),
            severity: Severity::Error,
            message: String::new(),
            origin: String::new(),
        });
        let file = FileProblems { path: "a".into(), text: Rope::from_str(text), problems: problems.collect() };
        ProblemOverlay::new(&file, &Rope::from_str(current))
    }

    fn marked(overlay: &ProblemOverlay, current: &str) -> Vec<(usize, String)> {
        let lines = current.split('\n').enumerate();
        lines
            .flat_map(|(line, text)| {
                overlay.in_line(line, text).into_iter().map(move |(range, _)| (line, text[range].to_owned()))
            })
            .collect()
    }

    #[test]
    fn problems_can_span_lines() {
        let text = "é one {\n\n  two\n}";
        let overlay = overlay(text, &[((0, 2), (2, 5))], text);
        assert_eq!(marked(&overlay, text), [(0, "one {".to_owned()), (2, "  two".to_owned())]);
        assert_eq!(overlay.lines().map(|(line, _)| line).collect::<Vec<_>>(), [0, 2]);
    }

    #[test]
    fn late_problems_find_their_place_in_the_changed_text() {
        let ranges = [((0, 0), (0, 3)), ((1, 0), (1, 3)), ((2, 0), (2, 5))];
        let current = "one\nnew\ntwo more\nthree";
        let overlay = overlay("one\ntwo\nthree", &ranges, current);
        assert_eq!(marked(&overlay, current), [(0, "one".to_owned()), (3, "three".to_owned())]);
    }
}
