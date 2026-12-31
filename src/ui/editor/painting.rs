use std::ops::Range;

use eframe::egui::{
    Align2, Color32, CornerRadius, Painter, Rect, Shape, Stroke, StrokeKind, pos2, vec2,
};

use super::line_layout::{LineLayout, TextMetrics};
use crate::editor::buffer::Buffer;
use crate::editor::document::Document;
use crate::editor::movement::is_word_char;
use crate::editor::row_map::{Row, RowMap};
use crate::git::line_diff::LineMarkerKind;
use crate::theme::ColorTheme;
use crate::ui::fonts;

/// One visible row and where it is drawn.
pub struct VisibleRow {
    pub row: Row,
    /// Character offsets of the row in the document, without a line break.
    pub range: Range<usize>,
    pub text: String,
    pub layout: LineLayout,
    /// Horizontal position of the text without scrolling, which later rows of a line have indented.
    pub left: f32,
    pub top: f32,
}

impl VisibleRow {
    /// Horizontal position of an offset in this row, without scrolling.
    pub fn x_of(&self, offset: usize) -> f32 {
        self.left + self.layout.x_of(offset - self.range.start)
    }
}

/// Draws the parts of the text area, from the background up.
pub struct TextPainter<'a> {
    pub painter: &'a Painter,
    pub theme: &'a ColorTheme,
    pub metrics: TextMetrics,
    pub rows: &'a [VisibleRow],
    /// Horizontal position of column zero, already scrolled.
    pub text_left: f32,
    pub area: Rect,
}

impl TextPainter<'_> {
    pub fn current_line(&self, line: usize) {
        for visible in self.rows.iter().filter(|visible| visible.row.line == line) {
            let rect = Rect::from_min_size(
                pos2(self.area.left(), visible.top),
                vec2(self.area.width(), self.metrics.line_height),
            );
            let color = self.theme.color("editor.lineHighlightBackground");
            self.painter.rect_filled(rect, CornerRadius::ZERO, color);
        }
    }

    /// Fills a range of the document. A selected line break shows as a narrow block.
    pub fn range(&self, range: &Range<usize>, fill: Color32, border: Option<Color32>) {
        for row in self.rows {
            let Range { start: row_start, end: row_end } = row.range;
            if range.end < row_start || range.start > row_end || range.is_empty() {
                continue;
            }
            let left = row.x_of(range.start.max(row_start));
            let mut right = row.x_of(range.end.min(row_end));
            if range.end > row_end && row.row.is_last_of_line {
                right += self.metrics.char_width * 0.6;
            }
            if right <= left {
                continue;
            }
            let rect = Rect::from_min_max(
                pos2(self.text_left + left, row.top),
                pos2(self.text_left + right, row.top + self.metrics.line_height),
            );
            let radius = CornerRadius::same(2);
            self.painter.rect_filled(rect, radius, fill);
            if let Some(color) = border {
                let stroke = Stroke::new(1.0, color);
                self.painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
            }
        }
    }

    pub fn indent_guides(&self, tab_width: usize) {
        let color = self.theme.color("editorWhitespace.foreground").gamma_multiply(0.6);
        let mut depth_above = 0;
        for row in self.rows {
            let is_blank = row.text.trim().is_empty();
            let depth = if row.row.index > 0 {
                row.row.indent.div_ceil(tab_width)
            } else if is_blank {
                depth_above
            } else {
                indentation_width(&row.text, tab_width).div_ceil(tab_width)
            };
            depth_above = depth;
            for level in 0..depth {
                let x = self.text_left + (level * tab_width) as f32 * self.metrics.char_width;
                let range = row.top..=row.top + self.metrics.line_height;
                self.painter.vline(x.round() + 0.5, range, Stroke::new(1.0, color));
            }
        }
    }

    /// Marks other places of the word at the cursor or of the selected text.
    pub fn occurrences(&self, document: &Document, wanted: &str, selected: &Range<usize>, is_whole_word: bool) {
        let (Some(first), Some(last)) = (self.rows.first(), self.rows.last()) else {
            return;
        };
        let color = self.theme.color("editor.wordHighlightBackground");
        let length = wanted.chars().count();
        let text = document.slice(first.range.start..last.range.end);
        let (mut start, mut counted_bytes) = (first.range.start, 0);
        for (byte, _) in text.match_indices(wanted) {
            start += text[counted_bytes..byte].chars().count();
            counted_bytes = byte;
            let range = start..start + length;
            let before = range.start.checked_sub(1).and_then(|offset| document.char_at(offset));
            let is_inside_word = [before, document.char_at(range.end)].into_iter().flatten().any(is_word_char);
            if range != *selected && !(is_whole_word && is_inside_word) {
                self.range(&range, color, None);
            }
        }
    }

    /// Underlines the part of a range that is in a row, the way editors mark mistakes.
    pub fn wave(&self, row: &VisibleRow, range: &Range<usize>, color: Color32) {
        const STEP: f32 = 2.0;
        const HEIGHT: f32 = 2.0;
        let (start, end) = (range.start.max(row.range.start), range.end.min(row.range.end));
        if start >= end {
            return;
        }
        let left = (self.text_left + row.x_of(start)).max(self.area.left());
        let right = (self.text_left + row.x_of(end)).min(self.area.right());
        let bottom = row.top + self.metrics.line_height - 1.0;
        let count = ((right - left) / STEP).ceil().max(0.0) as usize;
        let points = (0..=count).map(|index| {
            let y = if index % 2 == 0 { bottom } else { bottom - HEIGHT };
            pos2((left + index as f32 * STEP).min(right), y)
        });
        if count > 0 {
            self.painter.add(Shape::line(points.collect(), Stroke::new(1.0, color)));
        }
    }

    pub fn text(&self) {
        for row in self.rows {
            let position = pos2(self.text_left + row.left, row.top);
            row.layout.paint(self.painter, position, self.metrics.line_height);
        }
    }

    /// Screen rectangle of a cursor, if its row is visible.
    pub fn cursor_rect(&self, offset: usize) -> Option<Rect> {
        let row = self.rows.iter().rev().find(|row| row.range.start <= offset)?;
        // Below the last visible row, the cursor may be in a later row of the same line.
        let is_in_row = offset < row.range.end || offset == row.range.end && row.row.is_last_of_line;
        if !is_in_row {
            return None;
        }
        let x = self.text_left + row.x_of(offset);
        Some(Rect::from_min_size(
            pos2(x.round(), row.top),
            vec2(2.0, self.metrics.line_height),
        ))
    }
}

pub fn indentation_width(text: &str, tab_width: usize) -> usize {
    let mut width = 0;
    for character in text.chars() {
        match character {
            ' ' => width += 1,
            '\t' => width += tab_width - width % tab_width,
            _ => break,
        }
    }
    width
}

/// Draws line numbers and the bars that show changes since the last commit.
pub fn gutter(
    painter: &Painter,
    theme: &ColorTheme,
    metrics: TextMetrics,
    rect: Rect,
    visible: &[VisibleRow],
    rows: &RowMap,
    buffer: &Buffer,
) {
    let current_line = buffer.document.line_of(buffer.document.primary().head);
    for VisibleRow { row, top, .. } in visible.iter().filter(|visible| visible.row.index == 0) {
        let color = if row.line == current_line {
            theme.color("editorLineNumber.activeForeground")
        } else {
            theme.color("editorLineNumber.foreground").gamma_multiply(0.7)
        };
        let position = pos2(rect.right() - 20.0, top + metrics.line_height / 2.0);
        painter.text(
            position,
            Align2::RIGHT_CENTER,
            row.line + 1,
            fonts::code(metrics.font_size),
            color,
        );
    }
    let (Some(first), Some(last)) = (visible.first(), visible.last()) else {
        return;
    };
    let first_row = (rows.first_row(first.row.line) + first.row.index) as f32;
    let bar_left = rect.right() - 12.0;
    for marker in buffer.markers() {
        if marker.lines.end < first.row.line || marker.lines.start > last.row.line {
            continue;
        }
        let top_of = |line: usize| {
            first.top + (rows.first_row(line) as f32 - first_row) * metrics.line_height
        };
        let (color, top, bottom) = match marker.kind {
            LineMarkerKind::Added => (
                theme.color("editorGutter.addedBackground"),
                top_of(marker.lines.start),
                top_of(marker.lines.end),
            ),
            LineMarkerKind::Modified => (
                theme.color("editorGutter.modifiedBackground"),
                top_of(marker.lines.start),
                top_of(marker.lines.end),
            ),
            LineMarkerKind::Deleted => {
                let y = top_of(marker.lines.start);
                (theme.color("editorGutter.deletedBackground"), y - 2.0, y + 2.0)
            }
        };
        let width = if marker.kind == LineMarkerKind::Deleted { 6.0 } else { 3.0 };
        let bar = Rect::from_min_max(pos2(bar_left, top), pos2(bar_left + width, bottom));
        painter.rect_filled(bar, CornerRadius::ZERO, color);
    }
}
