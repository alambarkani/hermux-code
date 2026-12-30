use std::ops::Range;

use similar::{Algorithm, DiffOp, capture_diff_slices};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineMarkerKind {
    Added,
    Modified,
    /// Lines were removed above this line.
    Deleted,
}

/// A coloured bar next to the line numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMarker {
    pub lines: Range<usize>,
    pub kind: LineMarkerKind,
}

pub fn line_markers(original: &str, current: &str) -> Vec<LineMarker> {
    diff_lines(original, current)
        .into_iter()
        .filter_map(|operation| {
            let lines = operation.new_range();
            let kind = match operation {
                DiffOp::Equal { .. } => return None,
                DiffOp::Insert { .. } => LineMarkerKind::Added,
                DiffOp::Replace { .. } => LineMarkerKind::Modified,
                DiffOp::Delete { .. } => LineMarkerKind::Deleted,
            };
            Some(LineMarker { lines, kind })
        })
        .collect()
}

/// One row of a side-by-side comparison. Line numbers count from zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRow {
    pub left: Option<(usize, String)>,
    pub right: Option<(usize, String)>,
    pub is_changed: bool,
}

pub fn side_by_side(original: &str, current: &str) -> Vec<DiffRow> {
    let old: Vec<&str> = original.lines().collect();
    let new: Vec<&str> = current.lines().collect();
    let cell = |lines: &[&str], range: &Range<usize>, offset: usize| {
        let index = range.start + offset;
        (index < range.end).then(|| (index, lines[index].to_owned()))
    };
    diff_lines(original, current)
        .into_iter()
        .flat_map(|operation| {
            let is_changed = !matches!(operation, DiffOp::Equal { .. });
            let (old_range, new_range) = (operation.old_range(), operation.new_range());
            let height = old_range.len().max(new_range.len());
            (0..height)
                .map(|offset| DiffRow {
                    left: cell(&old, &old_range, offset),
                    right: cell(&new, &new_range, offset),
                    is_changed,
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn diff_lines(original: &str, current: &str) -> Vec<DiffOp> {
    let old: Vec<&str> = original.lines().collect();
    let new: Vec<&str> = current.lines().collect();
    capture_diff_slices(Algorithm::Patience, &old, &new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_cover_added_modified_and_deleted_lines() {
        let markers = line_markers("a\nb\nc\nd\n", "a\nB\nc\nnew\nd\n");
        assert_eq!(
            markers,
            [
                LineMarker {
                    lines: 1..2,
                    kind: LineMarkerKind::Modified
                },
                LineMarker {
                    lines: 3..4,
                    kind: LineMarkerKind::Added
                }
            ]
        );
        assert_eq!(
            line_markers("a\nb\n", "b\n"),
            [LineMarker {
                lines: 0..0,
                kind: LineMarkerKind::Deleted
            }]
        );
    }

    #[test]
    fn side_by_side_rows_leave_gaps_for_missing_lines() {
        let rows = side_by_side("a\nb\n", "a\nx\ny\n");
        assert_eq!(
            rows[2],
            DiffRow {
                left: None,
                right: Some((2, "y".to_owned())),
                is_changed: true
            }
        );
    }
}
