use std::ops::Range;

/// A cursor with an optional selected range. Offsets are character positions in the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
    /// The column that vertical movement tries to return to after passing shorter lines.
    pub preferred_column: Option<usize>,
}

impl Selection {
    pub fn caret(offset: usize) -> Self {
        Self::new(offset, offset)
    }

    pub fn new(anchor: usize, head: usize) -> Self {
        Self {
            anchor,
            head,
            preferred_column: None,
        }
    }

    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn range(&self) -> Range<usize> {
        self.start()..self.end()
    }

    pub fn is_caret(&self) -> bool {
        self.anchor == self.head
    }

    /// Moves the head, keeping the anchor only while extending.
    pub fn moved_to(&self, head: usize, extend: bool) -> Self {
        Self::new(if extend { self.anchor } else { head }, head)
    }
}

/// Sorts selections and merges the ones that touch. The primary selection stays last.
pub fn normalize(selections: &mut Vec<Selection>) {
    let Some(primary) = selections.last().copied() else {
        return;
    };
    selections.sort_by_key(|selection| (selection.start(), selection.end()));
    let mut merged: Vec<Selection> = Vec::with_capacity(selections.len());
    for selection in selections.drain(..) {
        match merged.last_mut() {
            Some(previous) if overlaps(previous, &selection) => {
                let start = previous.start().min(selection.start());
                let end = previous.end().max(selection.end());
                let forward = selection.head >= selection.anchor;
                *previous = if forward {
                    Selection::new(start, end)
                } else {
                    Selection::new(end, start)
                };
            }
            _ => merged.push(selection),
        }
    }
    let primary_index = merged
        .iter()
        .position(|selection| {
            selection.start() <= primary.start() && primary.end() <= selection.end()
        })
        .unwrap_or(merged.len() - 1);
    let primary = merged.remove(primary_index);
    merged.push(primary);
    *selections = merged;
}

fn overlaps(first: &Selection, second: &Selection) -> bool {
    second.start() < first.end()
        || (second.start() == first.end() && (first.is_caret() || second.is_caret()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_selections_merge_and_primary_stays_last() {
        let mut selections = vec![
            Selection::new(10, 14),
            Selection::new(12, 18),
            Selection::new(0, 3),
        ];
        normalize(&mut selections);
        assert_eq!(selections, vec![Selection::new(10, 18), Selection::new(0, 3)]);
    }

    #[test]
    fn adjacent_ranges_stay_separate_but_duplicate_carets_merge() {
        let mut selections = vec![
            Selection::new(0, 3),
            Selection::new(3, 6),
            Selection::caret(9),
            Selection::caret(9),
        ];
        normalize(&mut selections);
        assert_eq!(
            selections,
            vec![Selection::new(0, 3), Selection::new(3, 6), Selection::caret(9)]
        );
    }
}
