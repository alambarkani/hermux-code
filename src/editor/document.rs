use std::collections::VecDeque;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ropey::Rope;

use super::selection::{Selection, normalize};
use super::text_decoding::Decoding;
use super::text_encoding::TextEncoding;
use super::text_file::{FileFormat, LineEnding, LoadedText};

/// Replaces a character range with new text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

impl Edit {
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self {
            range,
            text: text.into(),
        }
    }
}

/// Decides whether an edit is undone together with the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Deleting,
    Other,
}

#[derive(Clone, Debug)]
struct AppliedEdit {
    start: usize,
    removed: String,
    inserted: String,
}

#[derive(Clone, Debug)]
struct Transaction {
    /// Ordered from the end of the document to its start.
    edits: Vec<AppliedEdit>,
    before: Vec<Selection>,
    after: Vec<Selection>,
    kind: EditKind,
    group: u64,
}

/// The lines touched by one edit, in the coordinates that hold right after that edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineChange {
    pub first_line: usize,
    pub removed_lines: usize,
    pub added_lines: usize,
}

/// Whoever is further behind than this has to look at the whole text again.
const MAX_RECENT_CHANGES: usize = 1000;

/// Text, cursors and undo history of one open file. Knows nothing about how it is drawn.
pub struct Document {
    rope: Rope,
    path: Option<PathBuf>,
    untitled_number: usize,
    pub format: FileFormat,
    pub modified_on_disk: Option<SystemTime>,
    /// Differs from the one in `format` until a new encoding is saved.
    encoding_on_disk: TextEncoding,
    chosen_encoding: Option<TextEncoding>,
    is_lossy: bool,
    selections: Vec<Selection>,
    undo_stack: Vec<Transaction>,
    redo_stack: Vec<Transaction>,
    next_group: u64,
    saved_group: Option<u64>,
    revision: u64,
    line_changes: Vec<LineChange>,
    /// The changes that led to the last revisions, one for each.
    recent_changes: VecDeque<LineChange>,
}

impl Document {
    pub fn untitled(number: usize) -> Self {
        Self::build(None, number, LoadedText::default())
    }

    pub fn from_loaded(path: PathBuf, loaded: LoadedText) -> Self {
        Self::build(Some(path), 0, loaded)
    }

    fn build(path: Option<PathBuf>, untitled_number: usize, loaded: LoadedText) -> Self {
        Self {
            rope: Rope::from_str(&loaded.text),
            path,
            untitled_number,
            format: loaded.format,
            modified_on_disk: loaded.modified,
            encoding_on_disk: loaded.format.encoding,
            chosen_encoding: loaded.chosen_encoding,
            is_lossy: loaded.is_lossy,
            selections: vec![Selection::caret(0)],
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            next_group: 1,
            saved_group: Some(0),
            revision: 0,
            line_changes: Vec::new(),
            recent_changes: VecDeque::new(),
        }
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn set_path(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    pub fn title(&self) -> String {
        self.path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("Untitled-{}", self.untitled_number))
    }

    /// Changes how lines end when the file is saved, which counts as an unsaved change.
    pub fn set_line_ending(&mut self, line_ending: LineEnding) {
        if self.format.line_ending != line_ending {
            self.format.line_ending = line_ending;
            self.mark_unsaved();
        }
    }

    /// Changes how the characters are stored when the file is saved, which counts as an unsaved change.
    pub fn set_encoding(&mut self, encoding: TextEncoding, has_bom: bool) {
        if (self.format.encoding, self.format.has_bom) != (encoding, has_bom) {
            self.format.encoding = encoding;
            self.format.has_bom = has_bom;
            self.mark_unsaved();
        }
    }

    pub fn encoding_on_disk(&self) -> TextEncoding {
        self.encoding_on_disk
    }

    /// The encoding that the user has picked for reading the file, if any.
    pub fn chosen_encoding(&self) -> Option<TextEncoding> {
        self.chosen_encoding
    }

    /// How to read the file again.
    pub fn decoding(&self, fallback: TextEncoding) -> Decoding {
        self.chosen_encoding.map_or(Decoding::Detected { fallback }, Decoding::Chosen)
    }

    /// The text does not show everything that is in the file, so saving it would lose something.
    pub fn is_lossy(&self) -> bool {
        self.is_lossy
    }

    /// For when the user has agreed, or the file with the original bytes stays.
    pub fn accept_losses(&mut self) {
        self.is_lossy = false;
        self.mark_unsaved();
    }

    /// Makes the document count as changed, whatever is undone.
    pub fn mark_unsaved(&mut self) {
        self.saved_group = None;
    }

    /// Changes whenever the text changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_group != Some(self.current_group())
    }

    pub fn mark_saved(&mut self, modified: Option<SystemTime>) {
        self.saved_group = Some(self.current_group());
        self.modified_on_disk = modified;
        if self.encoding_on_disk != self.format.encoding {
            self.encoding_on_disk = self.format.encoding;
            // A code page that the user has picked could not be detected.
            self.chosen_encoding = Some(self.format.encoding).filter(|encoding| encoding.is_code_page());
        }
        self.break_undo_group();
    }

    fn current_group(&self) -> u64 {
        self.undo_stack.last().map_or(0, |last| last.group)
    }

    /// Replaces the text with what is on disk. The change can be undone, except when the earlier
    /// text was read in another way, because it could then be saved with wrong characters.
    pub fn reload(&mut self, loaded: LoadedText) {
        if self.text() != loaded.text {
            let caret = self.primary().head.min(loaded.text.chars().count());
            let edit = Edit::new(0..self.rope.len_chars(), loaded.text);
            self.apply(vec![edit], EditKind::Other, Some(vec![Selection::caret(caret)]));
        }
        if self.is_lossy || loaded.is_lossy || self.encoding_on_disk != loaded.format.encoding {
            self.undo_stack.clear();
            self.redo_stack.clear();
        }
        self.format = loaded.format;
        self.mark_saved(loaded.modified);
        self.chosen_encoding = loaded.chosen_encoding;
        self.is_lossy = loaded.is_lossy;
    }

    pub fn selections(&self) -> &[Selection] {
        &self.selections
    }

    pub fn primary(&self) -> Selection {
        *self
            .selections
            .last()
            .expect("a document always has at least one cursor")
    }

    pub fn set_selections(&mut self, mut selections: Vec<Selection>) {
        if selections.is_empty() {
            return;
        }
        let limit = self.rope.len_chars();
        for selection in &mut selections {
            selection.anchor = selection.anchor.min(limit);
            selection.head = selection.head.min(limit);
        }
        normalize(&mut selections);
        self.selections = selections;
    }

    pub fn set_selection(&mut self, selection: Selection) {
        self.set_selections(vec![selection]);
    }

    /// Line changes since the last call, oldest first.
    pub fn take_line_changes(&mut self) -> Vec<LineChange> {
        std::mem::take(&mut self.line_changes)
    }

    /// Line changes since an earlier revision, oldest first, if that was not too long ago.
    pub fn line_changes_since(&self, revision: u64) -> Option<impl Iterator<Item = &LineChange>> {
        let count = usize::try_from(self.revision.checked_sub(revision)?).ok()?;
        let known_before = self.recent_changes.len().checked_sub(count)?;
        Some(self.recent_changes.iter().skip(known_before))
    }

    /// Applies non-overlapping edits as one undoable step. Without `after`, each cursor
    /// ends up behind the text inserted at the edit with the same position in the list.
    pub fn apply(&mut self, mut edits: Vec<Edit>, kind: EditKind, after: Option<Vec<Selection>>) {
        edits.retain(|edit| !edit.range.is_empty() || !edit.text.is_empty());
        if edits.is_empty() {
            if let Some(after) = after {
                self.set_selections(after);
            }
            return;
        }
        edits.sort_by_key(|edit| (edit.range.start, edit.range.end));

        let before = self.selections.clone();
        let after = after.unwrap_or_else(|| carets_after(&edits));
        let applied: Vec<AppliedEdit> = edits
            .into_iter()
            .rev()
            .map(|edit| self.replace(edit.range, edit.text))
            .collect();

        let group = self.group_for(kind, &before, &applied);
        self.redo_stack.clear();
        self.set_selections(after);
        self.undo_stack.push(Transaction {
            edits: applied,
            before,
            after: self.selections.clone(),
            kind,
            group,
        });
    }

    /// Makes the next edit start its own undo step.
    pub fn break_undo_group(&mut self) {
        if let Some(last) = self.undo_stack.last_mut() {
            last.kind = EditKind::Other;
        }
    }

    pub fn undo(&mut self) {
        let Some(group) = self.undo_stack.last().map(|last| last.group) else {
            return;
        };
        while self.undo_stack.last().is_some_and(|last| last.group == group) {
            let transaction = self.undo_stack.pop().expect("the last entry was just checked");
            for edit in transaction.edits.iter().rev() {
                let end = edit.start + edit.inserted.chars().count();
                self.replace(edit.start..end, edit.removed.clone());
            }
            self.set_selections(transaction.before.clone());
            self.redo_stack.push(transaction);
        }
    }

    pub fn redo(&mut self) {
        let Some(group) = self.redo_stack.last().map(|last| last.group) else {
            return;
        };
        while self.redo_stack.last().is_some_and(|last| last.group == group) {
            let transaction = self.redo_stack.pop().expect("the last entry was just checked");
            for edit in &transaction.edits {
                let end = edit.start + edit.removed.chars().count();
                self.replace(edit.start..end, edit.inserted.clone());
            }
            self.set_selections(transaction.after.clone());
            self.undo_stack.push(transaction);
        }
    }

    fn replace(&mut self, range: Range<usize>, inserted: String) -> AppliedEdit {
        let removed = self.rope.slice(range.clone()).to_string();
        let change = LineChange {
            first_line: self.rope.char_to_line(range.start),
            removed_lines: removed.matches('\n').count(),
            added_lines: inserted.matches('\n').count(),
        };
        self.line_changes.push(change);
        if self.recent_changes.len() == MAX_RECENT_CHANGES {
            self.recent_changes.pop_front();
        }
        self.recent_changes.push_back(change);
        self.rope.remove(range.clone());
        self.rope.insert(range.start, &inserted);
        self.revision += 1;
        AppliedEdit {
            start: range.start,
            removed,
            inserted,
        }
    }

    fn group_for(&mut self, kind: EditKind, before: &[Selection], applied: &[AppliedEdit]) -> u64 {
        let continues_previous = kind != EditKind::Other
            && self.redo_stack.is_empty()
            && applied.iter().all(|edit| !edit.inserted.contains('\n'))
            && self
                .undo_stack
                .last()
                .is_some_and(|last| last.kind == kind && same_offsets(&last.after, before));
        // A saved state must stay reachable by undo, so edits after a save never join its group.
        let previous_is_saved = self.saved_group == Some(self.current_group());
        if continues_previous && !previous_is_saved {
            return self.current_group();
        }
        let group = self.next_group;
        self.next_group += 1;
        group
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    pub fn line_of(&self, offset: usize) -> usize {
        self.rope.char_to_line(offset.min(self.rope.len_chars()))
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line.min(self.line_count()))
    }

    /// The offset behind the last character of a line, before its line break.
    pub fn line_end(&self, line: usize) -> usize {
        self.line_start(line) + self.line_length(line)
    }

    pub fn line_length(&self, line: usize) -> usize {
        let slice = self.rope.line(line);
        let length = slice.len_chars();
        if length > 0 && slice.char(length - 1) == '\n' {
            length - 1
        } else {
            length
        }
    }

    pub fn line_text(&self, line: usize) -> String {
        self.rope.slice(self.line_start(line)..self.line_end(line)).to_string()
    }

    pub fn line_and_column(&self, offset: usize) -> (usize, usize) {
        let line = self.line_of(offset);
        (line, offset - self.line_start(line))
    }

    pub fn offset_at(&self, line: usize, column: usize) -> usize {
        let line = line.min(self.line_count() - 1);
        self.line_start(line) + column.min(self.line_length(line))
    }

    pub fn char_at(&self, offset: usize) -> Option<char> {
        self.rope.get_char(offset)
    }

    pub fn slice(&self, range: Range<usize>) -> String {
        self.rope.slice(range).to_string()
    }
}

fn same_offsets(first: &[Selection], second: &[Selection]) -> bool {
    first.len() == second.len()
        && first
            .iter()
            .zip(second)
            .all(|(a, b)| a.anchor == b.anchor && a.head == b.head)
}

fn carets_after(edits: &[Edit]) -> Vec<Selection> {
    let mut shift = 0isize;
    edits
        .iter()
        .map(|edit| {
            let inserted = edit.text.chars().count();
            let caret = edit.range.start.saturating_add_signed(shift) + inserted;
            shift += inserted as isize - edit.range.len() as isize;
            Selection::caret(caret)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::test_support::document;

    fn type_text(document: &mut Document, text: &str) {
        for character in text.chars() {
            let caret = document.primary().head;
            let edit = Edit::new(caret..caret, character.to_string());
            document.apply(vec![edit], EditKind::Typing, None);
        }
    }

    #[test]
    fn several_edits_undo_and_redo_as_one_step() {
        let mut document = document("a b c");
        let edits = vec![Edit::new(0..1, "first"), Edit::new(4..5, "last")];
        document.apply(edits, EditKind::Other, None);
        assert_eq!(document.text(), "first b last");
        assert_eq!(
            document.selections(),
            [Selection::caret(5), Selection::caret(12)]
        );
        document.undo();
        assert_eq!(document.text(), "a b c");
        document.redo();
        assert_eq!(document.text(), "first b last");
    }

    #[test]
    fn typing_is_undone_together_until_the_cursor_moves() {
        let mut document = document("");
        type_text(&mut document, "one");
        document.set_selection(Selection::caret(0));
        type_text(&mut document, "two");
        document.undo();
        assert_eq!(document.text(), "one");
        document.undo();
        assert_eq!(document.text(), "");
    }

    #[test]
    fn undoing_back_to_the_saved_text_clears_the_dirty_mark() {
        let mut document = document("");
        type_text(&mut document, "ab");
        document.mark_saved(None);
        type_text(&mut document, "c");
        assert!(document.is_dirty());
        document.undo();
        assert_eq!((document.text().as_str(), document.is_dirty()), ("ab", false));
        document.undo();
        assert!(document.is_dirty());
    }

    #[test]
    fn line_changes_describe_added_and_removed_lines() {
        let mut document = document("one\ntwo\nthree");
        document.apply(vec![Edit::new(2..9, "x\ny\nz\n")], EditKind::Other, None);
        assert_eq!(
            document.take_line_changes(),
            [LineChange {
                first_line: 0,
                removed_lines: 2,
                added_lines: 3
            }]
        );
    }
}
