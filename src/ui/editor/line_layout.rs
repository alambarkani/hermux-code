use std::sync::Arc;

use eframe::egui::epaint::text::{ByteIndex, CharIndex, LayoutSection, VariationCoords};
use eframe::egui::text::{CCursor, LayoutJob};
use eframe::egui::{Color32, Galley, Painter, Pos2, TextFormat, Ui, Vec2};

use crate::editor::highlighter::Span;
use crate::ui::fonts;

/// The rest of a longer line is not drawn, which keeps minified files usable.
const MAX_DRAWN_CHARS: usize = 10_000;
const BOLD_WEIGHT: f32 = 700.0;

/// Sizes of the monospaced text grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextMetrics {
    pub font_size: f32,
    pub char_width: f32,
    pub line_height: f32,
}

impl TextMetrics {
    pub fn new(ui: &Ui, font_size: f32) -> Self {
        let char_width = ui.fonts_mut(|fonts| fonts.glyph_width(&fonts::code(font_size), '0'));
        Self {
            font_size,
            char_width,
            line_height: (font_size * 1.4).round(),
        }
    }
}

/// One drawn line. Tabs are drawn as spaces up to the next tab stop, so columns in the text
/// and characters on screen can differ.
pub struct LineLayout {
    galley: Arc<Galley>,
    /// Screen position of each column, present only for lines with tabs.
    column_starts: Option<Vec<usize>>,
    column_count: usize,
}

impl LineLayout {
    pub fn new(
        painter: &Painter,
        metrics: TextMetrics,
        tab_width: usize,
        text: &str,
        spans: &[Span],
        default_color: Color32,
    ) -> Self {
        let mut job = LayoutJob {
            break_on_newline: false,
            ..LayoutJob::default()
        };
        job.wrap.max_width = f32::INFINITY;
        let mut column_starts = Vec::new();
        let mut screen_column = 0;
        let mut section_start = 0;
        let mut has_tabs = false;
        let mut spans = spans.iter().peekable();
        let mut current = spans.next();
        for (byte, character) in text.char_indices().take(MAX_DRAWN_CHARS) {
            while current.is_some_and(|span| span.end <= byte) {
                push_section(&mut job, &mut section_start, metrics, current, default_color);
                current = spans.next();
            }
            column_starts.push(screen_column);
            if character == '\t' {
                has_tabs = true;
                let width = tab_width - screen_column % tab_width;
                job.text.extend(std::iter::repeat_n(' ', width));
                screen_column += width;
            } else {
                job.text.push(character);
                screen_column += 1;
            }
        }
        push_section(&mut job, &mut section_start, metrics, current, default_color);
        let column_count = column_starts.len();
        column_starts.push(screen_column);
        Self {
            galley: painter.layout_job(job),
            column_starts: has_tabs.then_some(column_starts),
            column_count,
        }
    }

    /// Horizontal position of a column, from the start of the line.
    pub fn x_of(&self, column: usize) -> f32 {
        let column = column.min(self.column_count);
        let index = self
            .column_starts
            .as_ref()
            .map_or(column, |starts| starts[column]);
        let cursor = CCursor::new(CharIndex(index));
        self.galley.pos_from_cursor(cursor).min.x
    }

    /// The column whose left edge is closest to a horizontal position.
    pub fn column_at(&self, x: f32) -> usize {
        let index = self.galley.cursor_from_pos(Vec2::new(x, 1.0)).index.0;
        match &self.column_starts {
            None => index.min(self.column_count),
            Some(starts) => {
                let after = starts.partition_point(|start| *start < index);
                if after == 0 {
                    return 0;
                }
                let after = after.min(self.column_count);
                let is_closer_to_previous =
                    index.abs_diff(starts[after - 1]) < starts[after].abs_diff(index);
                if is_closer_to_previous { after - 1 } else { after }
            }
        }
    }

    pub fn width(&self) -> f32 {
        self.galley.size().x
    }

    pub fn paint(&self, painter: &Painter, top_left: Pos2, line_height: f32) {
        let offset = (line_height - self.galley.size().y) / 2.0;
        let position = top_left + Vec2::new(0.0, offset);
        painter.galley(position, Arc::clone(&self.galley), Color32::PLACEHOLDER);
    }
}

fn push_section(
    job: &mut LayoutJob,
    start: &mut usize,
    metrics: TextMetrics,
    span: Option<&Span>,
    default_color: Color32,
) {
    let end = job.text.len();
    if end == *start {
        return;
    }
    let is_italic = span.is_some_and(|span| span.italic);
    let is_bold = span.is_some_and(|span| span.bold);
    job.sections.push(LayoutSection::new(
        ByteIndex(*start)..ByteIndex(end),
        TextFormat {
            font_id: if is_italic {
                fonts::code_italic(metrics.font_size)
            } else {
                fonts::code(metrics.font_size)
            },
            color: span.map_or(default_color, |span| span.color),
            coords: if is_bold {
                VariationCoords::new([(b"wght", BOLD_WEIGHT)])
            } else {
                VariationCoords::default()
            },
            ..TextFormat::default()
        },
    ));
    *start = end;
}
