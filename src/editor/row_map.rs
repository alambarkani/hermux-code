use std::ops::Range;

use super::document::Document;
use super::line_wrap::{CharWidth, LineWrap, WrapSize};

/// Which rows of the screen the lines of a document take. Without wrapping, each line is one row.
#[derive(Clone, Debug)]
pub struct RowMap {
    line_count: usize,
    wrapped: Option<WrappedLines>,
}

#[derive(Clone, Debug)]
struct WrappedLines {
    size: WrapSize,
    revision: u64,
    lines: Vec<LineWrap>,
    /// The first row of each line, and the number of rows at the end.
    first_rows: Vec<usize>,
}

/// One row of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: usize,
    /// Counts the rows of the line.
    pub index: usize,
    /// The columns of the line that are in this row.
    pub columns: Range<usize>,
    /// How far the row is indented, in columns. This does not include spaces in the text.
    pub indent: usize,
    pub is_last_of_line: bool,
}

impl Row {
    /// Behind the last character, a cursor would show up in the next row.
    pub fn last_cursor_column(&self) -> usize {
        if self.is_last_of_line { self.columns.end } else { self.columns.end - 1 }
    }
}

impl Default for RowMap {
    fn default() -> Self {
        Self::unwrapped(1)
    }
}

impl RowMap {
    pub fn unwrapped(line_count: usize) -> Self {
        Self { line_count, wrapped: None }
    }

    /// Follows the document, which has to be the same one every time. Wraps lines if a size is given.
    pub fn update(&mut self, document: &Document, size: Option<WrapSize>, char_width: CharWidth) {
        self.line_count = document.line_count();
        match size {
            None => self.wrapped = None,
            Some(size) => {
                let known = self.wrapped.take();
                self.wrapped = Some(WrappedLines::updated(known, document, size, char_width));
            }
        }
    }

    /// Nothing if lines are not wrapped.
    pub fn wrap_size(&self) -> Option<WrapSize> {
        self.wrapped.as_ref().map(|wrapped| wrapped.size)
    }

    pub fn row_count(&self) -> usize {
        self.first_row(self.line_count)
    }

    /// The first row of a line. The line after the last one starts behind all rows.
    pub fn first_row(&self, line: usize) -> usize {
        let line = line.min(self.line_count);
        self.wrapped.as_ref().map_or(line, |wrapped| wrapped.first_rows[line])
    }

    pub fn row(&self, document: &Document, row: usize) -> Row {
        let row = row.min(self.row_count() - 1);
        let Some(wrapped) = &self.wrapped else {
            return Row {
                line: row,
                index: 0,
                columns: 0..document.line_length(row),
                indent: 0,
                is_last_of_line: true,
            };
        };
        let line = wrapped.first_rows.partition_point(|first| *first <= row) - 1;
        let index = row - wrapped.first_rows[line];
        let wrap = &wrapped.lines[line];
        let end = wrap.row_end(index);
        Row {
            line,
            index,
            columns: wrap.row_start(index)..end.unwrap_or_else(|| document.line_length(line)),
            indent: wrap.row_indent(index),
            is_last_of_line: end.is_none(),
        }
    }

    pub fn row_at(&self, document: &Document, offset: usize) -> usize {
        let (line, column) = document.line_and_column(offset);
        let index = self.wrapped.as_ref().map_or(0, |wrapped| wrapped.lines[line].row_of(column));
        self.first_row(line) + index
    }

    /// Turns a distance from the top in rows into one in lines.
    pub fn lines_above(&self, rows: f64) -> f64 {
        let Some(wrapped) = &self.wrapped else {
            return rows;
        };
        let row = (rows.max(0.0) as usize).min(self.row_count() - 1);
        let line = wrapped.first_rows.partition_point(|first| *first <= row) - 1;
        let first = wrapped.first_rows[line];
        line as f64 + (rows - first as f64) / (wrapped.first_rows[line + 1] - first) as f64
    }

    /// Turns a distance from the top in lines into one in rows.
    pub fn rows_above(&self, lines: f64) -> f64 {
        let line = (lines.max(0.0) as usize).min(self.line_count - 1);
        let first = self.first_row(line);
        first as f64 + (lines - line as f64) * (self.first_row(line + 1) - first) as f64
    }
}

impl WrappedLines {
    fn updated(known: Option<Self>, document: &Document, size: WrapSize, char_width: CharWidth) -> Self {
        let revision = document.revision();
        let outdated = match known {
            Some(known) if known.size == size && known.revision == revision => return known,
            other => other,
        };
        let mut lines = outdated
            .filter(|known| known.size.tab_width == size.tab_width)
            .and_then(|known| known.lines_after_edits(document, size))
            .unwrap_or_else(|| vec![None; document.line_count()]);
        lines.resize(document.line_count(), None);
        let mut first_rows = Vec::with_capacity(lines.len() + 1);
        let mut row_count = 0;
        let lines = lines
            .into_iter()
            .enumerate()
            .map(|(line, known)| {
                let wrap = known.unwrap_or_else(|| wrap_line(document, line, size, char_width));
                first_rows.push(row_count);
                row_count += wrap.row_count();
                wrap
            })
            .collect();
        first_rows.push(row_count);
        Self { size, revision, lines, first_rows }
    }

    /// What is still right about the lines, or nothing if the edits are not known any more.
    fn lines_after_edits(self, document: &Document, size: WrapSize) -> Option<Vec<Option<LineWrap>>> {
        let changes = document.line_changes_since(self.revision)?;
        let is_right = |line: &LineWrap| self.size == size || !line.is_wrapped() && line.fits(size);
        let mut lines: Vec<Option<LineWrap>> =
            self.lines.into_iter().map(|line| is_right(&line).then_some(line)).collect();
        for change in changes {
            let end = (change.first_line + change.removed_lines + 1).min(lines.len());
            lines.splice(change.first_line..end, vec![None; change.added_lines + 1]);
        }
        Some(lines)
    }
}

fn wrap_line(document: &Document, line: usize, size: WrapSize, char_width: CharWidth) -> LineWrap {
    let start = document.line_start(line);
    LineWrap::new(document.rope().slice(start..document.line_end(line)).chars(), size, char_width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::document::{Edit, EditKind};
    use crate::editor::test_support::document;

    const SIZE: Option<WrapSize> = Some(WrapSize { row_width: 7, tab_width: 4 });

    fn wrapped(document: &Document) -> RowMap {
        let mut rows = RowMap::default();
        rows.update(document, SIZE, &mut |_| 1.0);
        rows
    }

    fn texts(rows: &RowMap, document: &Document) -> Vec<String> {
        (0..rows.row_count())
            .map(|row| {
                let row = rows.row(document, row);
                let start = document.line_start(row.line);
                document.slice(start + row.columns.start..start + row.columns.end)
            })
            .collect()
    }

    #[test]
    fn rows_and_offsets_belong_together() {
        let document = document("short\none two three\n\nend");
        let rows = wrapped(&document);
        assert_eq!(texts(&rows, &document), ["short", "one two ", "three", "", "end"]);
        assert_eq!([0, 6, 13, 14, 19, 20, 24].map(|offset| rows.row_at(&document, offset)), [0, 1, 1, 2, 2, 3, 4]);
        assert_eq!([0, 1, 2, 3, 4].map(|line| rows.first_row(line)), [0, 1, 3, 4, 5]);
        assert_eq!(rows.row(&document, 1).last_cursor_column(), 7);
        assert_eq!(rows.row(&document, 2).last_cursor_column(), 13);
        for (row, line) in [(0.5, 0.5), (1.0, 1.0), (2.0, 1.5), (3.0, 2.0), (4.5, 3.5)] {
            assert_eq!((rows.lines_above(row), rows.rows_above(line)), (line, row));
        }
    }

    #[test]
    fn edits_and_new_sizes_lead_to_the_same_rows_as_a_fresh_start() {
        let mut document = document("one two three\nshort\nfour five six\nlast line here");
        let mut rows = wrapped(&document);
        let edits = [
            (0..0, "zero "),
            (20..26, ""),
            (3..3, "\n\nnew lines of text\n"),
            (5..30, "x"),
            (0..0, "漢 "),
        ];
        for (range, text) in edits {
            document.apply(vec![Edit::new(range, text)], EditKind::Other, None);
            rows.update(&document, SIZE, &mut |_| 1.0);
            assert_eq!(texts(&rows, &document), texts(&wrapped(&document), &document));
        }
        document.undo();
        document.undo();
        for row_width in [20, 5, 9, 7] {
            let size = Some(WrapSize { row_width, tab_width: 4 });
            rows.update(&document, size, &mut |_| 1.0);
            let mut fresh = RowMap::default();
            fresh.update(&document, size, &mut |_| 1.0);
            assert_eq!(texts(&rows, &document), texts(&fresh, &document));
        }
        rows.update(&document, None, &mut |_| 1.0);
        assert_eq!(rows.row_count(), document.line_count());
    }
}
