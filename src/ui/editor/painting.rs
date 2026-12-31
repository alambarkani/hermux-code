use std::ops::Range;

use eframe::egui::{
    Align2, Color32, CornerRadius, Painter, Rect, Shape, Stroke, StrokeKind, pos2, vec2,
};

use super::line_layout::{LineLayout, TextMetrics};
use crate::editor::buffer::Buffer;
use crate::editor::movement::is_word_char;
use crate::git::line_diff::LineMarkerKind;
use crate::theme::ColorTheme;
use crate::ui::fonts;

/// One visible line and where it is drawn.
pub struct VisibleLine {
    pub line: usize,
    /// Character offset of the line start in the document.
    pub start: usize,
    pub text: String,
    pub layout: LineLayout,
    pub top: f32,
}

/// Draws the parts of the text area, from the background up.
pub struct TextPainter<'a> {
    pub painter: &'a Painter,
    pub theme: &'a ColorTheme,
    pub metrics: TextMetrics,
    pub lines: &'a [VisibleLine],
    /// Horizontal position of column zero, already scrolled.
    pub text_left: f32,
    pub area: Rect,
}

impl TextPainter<'_> {
    pub fn current_line(&self, line: usize) {
        if let Some(line) = self.lines.iter().find(|visible| visible.line == line) {
            let rect = Rect::from_min_size(
                pos2(self.area.left(), line.top),
                vec2(self.area.width(), self.metrics.line_height),
            );
            let color = self.theme.color("editor.lineHighlightBackground");
            self.painter.rect_filled(rect, CornerRadius::ZERO, color);
        }
    }

    /// Fills a range of the document. A selected line break shows as a narrow block.
    pub fn range(&self, range: &Range<usize>, fill: Color32, border: Option<Color32>) {
        for line in self.lines {
            let length = line.text.chars().count();
            let line_end = line.start + length;
            if range.end < line.start || range.start > line_end || range.is_empty() {
                continue;
            }
            let left = line.layout.x_of(range.start.max(line.start) - line.start);
            let mut right = line.layout.x_of(range.end.min(line_end) - line.start);
            if range.end > line_end {
                right += self.metrics.char_width * 0.6;
            }
            if right <= left {
                continue;
            }
            let rect = Rect::from_min_max(
                pos2(self.text_left + left, line.top),
                pos2(self.text_left + right, line.top + self.metrics.line_height),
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
        for line in self.lines {
            let is_blank = line.text.trim().is_empty();
            let depth = if is_blank {
                depth_above
            } else {
                indentation_width(&line.text, tab_width).div_ceil(tab_width)
            };
            depth_above = depth;
            for level in 0..depth {
                let x = self.text_left + (level * tab_width) as f32 * self.metrics.char_width;
                let range = line.top..=line.top + self.metrics.line_height;
                self.painter.vline(x.round() + 0.5, range, Stroke::new(1.0, color));
            }
        }
    }

    /// Marks other places of the word at the cursor or of the selected text.
    pub fn occurrences(&self, wanted: &str, selected: &Range<usize>, is_whole_word: bool) {
        let color = self.theme.color("editor.wordHighlightBackground");
        let length = wanted.chars().count();
        for line in self.lines {
            for (byte, _) in line.text.match_indices(wanted) {
                let before = line.text[..byte].chars().next_back();
                let after = line.text[byte + wanted.len()..].chars().next();
                let is_inside_word = [before, after].into_iter().flatten().any(is_word_char);
                if is_whole_word && is_inside_word {
                    continue;
                }
                let start = line.start + line.text[..byte].chars().count();
                let range = start..start + length;
                if range != *selected {
                    self.range(&range, color, None);
                }
            }
        }
    }

    /// Underlines bytes of a line the way editors mark mistakes.
    pub fn wave(&self, line: &VisibleLine, bytes: &Range<usize>, color: Color32) {
        const STEP: f32 = 2.0;
        const HEIGHT: f32 = 2.0;
        let x = |byte: usize| self.text_left + line.layout.x_of(line.text[..byte].chars().count());
        let left = x(bytes.start).max(self.area.left());
        let right = x(bytes.end).min(self.area.right());
        let bottom = line.top + self.metrics.line_height - 1.0;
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
        for line in self.lines {
            let position = pos2(self.text_left, line.top);
            line.layout.paint(self.painter, position, self.metrics.line_height);
        }
    }

    /// Screen rectangle of a cursor, if its line is visible.
    pub fn cursor_rect(&self, offset: usize) -> Option<Rect> {
        let line = self
            .lines
            .iter()
            .rev()
            .find(|line| line.start <= offset)
            .filter(|line| offset <= line.start + line.text.chars().count())?;
        let x = self.text_left + line.layout.x_of(offset - line.start);
        Some(Rect::from_min_size(
            pos2(x.round(), line.top),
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
    lines: &[VisibleLine],
    buffer: &Buffer,
) {
    let current_line = buffer.document.line_of(buffer.document.primary().head);
    for line in lines {
        let color = if line.line == current_line {
            theme.color("editorLineNumber.activeForeground")
        } else {
            theme.color("editorLineNumber.foreground").gamma_multiply(0.7)
        };
        let position = pos2(rect.right() - 20.0, line.top + metrics.line_height / 2.0);
        painter.text(
            position,
            Align2::RIGHT_CENTER,
            line.line + 1,
            fonts::code(metrics.font_size),
            color,
        );
    }
    let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
        return;
    };
    let bar_left = rect.right() - 12.0;
    for marker in buffer.markers() {
        if marker.lines.end < first.line || marker.lines.start > last.line {
            continue;
        }
        let top_of = |line: usize| {
            first.top + (line as f32 - first.line as f32) * metrics.line_height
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
