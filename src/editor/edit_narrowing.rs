//! Some programs replace a whole file to change a few lines. Only touching what differs keeps the
//! cursors, the folds and the undo history useful.

use std::ops::Range;

use ropey::Rope;
use similar::{Algorithm, capture_diff_slices};

use super::document::Edit;

/// Splits edits that replace several lines into edits of what really changes.
pub fn narrow_edits(text: &Rope, edits: Vec<Edit>) -> Vec<Edit> {
    edits.into_iter().flat_map(|edit| narrow_edit(text, edit)).collect()
}

fn narrow_edit(text: &Rope, edit: Edit) -> Vec<Edit> {
    let old = text.slice(edit.range.clone()).to_string();
    if !old.contains('\n') {
        return vec![edit];
    }
    let old_lines: Vec<&str> = old.split_inclusive('\n').collect();
    let new_lines: Vec<&str> = edit.text.split_inclusive('\n').collect();
    let mut line_starts = vec![edit.range.start];
    for line in &old_lines {
        line_starts.push(line_starts[line_starts.len() - 1] + line.chars().count());
    }
    let mut narrowed = Vec::new();
    for operation in capture_diff_slices(Algorithm::Patience, &old_lines, &new_lines) {
        let (old_range, new_range) = (operation.old_range(), operation.new_range());
        if old_range.len() == new_range.len() {
            for (old_line, new_line) in old_range.zip(new_range) {
                narrowed.extend(narrow_line(line_starts[old_line], old_lines[old_line], new_lines[new_line]));
            }
        } else {
            let replaced = line_starts[old_range.start]..line_starts[old_range.end];
            narrowed.push(Edit::new(replaced, new_lines[new_range].concat()));
        }
    }
    narrowed
}

/// Leaves out what both lines start and end with.
fn narrow_line(start: usize, old: &str, new: &str) -> Option<Edit> {
    if old == new {
        return None;
    }
    let (old, new): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let (old_rest, new_rest) = (&old[prefix..], &new[prefix..]);
    let suffix = old_rest.iter().rev().zip(new_rest.iter().rev()).take_while(|(a, b)| a == b).count();
    let replaced: Range<usize> = start + prefix..start + old.len() - suffix;
    Some(Edit::new(replaced, new_rest[..new_rest.len() - suffix].iter().collect::<String>()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::selection::Selection;
    use crate::editor::test_support::document;

    fn replace_everything(old: &str, new: &str, cursor: usize) -> (String, usize) {
        let mut document = document(old);
        document.set_selection(Selection::caret(cursor));
        let whole = Edit::new(0..old.chars().count(), new);
        let edits = narrow_edits(document.rope(), vec![whole]);
        document.apply_keeping_selections(edits);
        (document.text(), document.primary().head)
    }

    #[test]
    fn the_cursor_stays_in_its_code_when_a_whole_file_is_replaced() {
        let old = "fn a(){\nlet é=1;\nb()\n}\n";
        let new = "fn a() {\n    let é = 1;\n    b()\n}\n";
        let before_b = |text: &str| text.chars().take_while(|character| *character != 'b').count();
        assert_eq!(replace_everything(old, new, before_b(old)), (new.to_owned(), before_b(new)));
    }

    #[test]
    fn any_two_texts_lead_to_the_new_one() {
        let texts = ["", "\n", "a", "a\n", "a\nb", "\n\na\nb\n", "b\na\n\n", "a\nx\ny\nb\n", "é\nb\n"];
        for old in texts {
            for new in texts {
                assert_eq!(replace_everything(old, new, 0).0, new, "{old:?}");
            }
        }
    }

    #[test]
    fn edits_inside_of_a_line_stay_as_they_are() {
        let text = Rope::from_str("abc\n");
        let edit = Edit::new(0..3, "abd");
        assert_eq!(narrow_edits(&text, vec![edit])[0].range, 0..3);
    }
}
