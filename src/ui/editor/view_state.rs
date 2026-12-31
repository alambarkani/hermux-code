use std::collections::HashMap;

use eframe::egui::{Rect, Ui};

use super::line_layout::TextMetrics;
use super::minimap::MinimapCache;
use super::mouse::MouseSelection;
use crate::editor::document::Document;
use crate::editor::find::FindState;
use crate::editor::line_wrap::WrapSize;
use crate::editor::row_map::RowMap;
use crate::ui::fonts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reveal {
    /// Scroll as little as needed to show the cursor.
    Nearest,
    /// Put the cursor in the middle if it is out of view.
    Center,
}

/// What one tab remembers about how it shows a document.
#[derive(Default)]
pub struct EditorViewState {
    pub find: FindState,
    pub(super) rows: RowMap,
    /// Where to wrap lines, if at all.
    pub(super) wrap_size: Option<WrapSize>,
    char_widths: CharWidths,
    pub(super) scroll_x: f32,
    /// In points. Kept in double precision because long files exceed what `f32` can address.
    pub(super) scroll_y: f64,
    pub(super) widest_line: f32,
    pub(super) reveal: Option<Reveal>,
    pub(super) wants_focus: bool,
    pub(super) mouse: MouseSelection,
    pub(super) minimap: MinimapCache,
    /// Whether names lead to their definition with Ctrl and a click.
    pub has_definitions: bool,
    /// The sign that was typed last, until somebody reacts to it.
    pub(super) typed: Option<char>,
    /// Text of an input method that is not final yet.
    pub(super) composition: String,
    /// When the cursor last moved, so that it starts blinking from its visible phase.
    pub(super) last_activity: f64,
}

impl EditorViewState {
    pub fn request_focus(&mut self) {
        self.wants_focus = true;
    }

    /// Scrolls to the cursor on the next frame.
    pub fn reveal_cursor(&mut self, reveal: Reveal) {
        self.reveal = Some(reveal);
    }

    pub fn reveal_centered(&mut self) {
        self.reveal_cursor(Reveal::Center);
    }

    pub fn reveal_nearest(&mut self) {
        self.reveal_cursor(Reveal::Nearest);
    }

    pub fn copy_scroll_from(&mut self, other: &Self) {
        self.rows = other.rows.clone();
        self.wrap_size = other.wrap_size;
        self.scroll_x = other.scroll_x;
        self.scroll_y = other.scroll_y;
    }

    /// Follows edits and the wrap size. When that changes, the text at the top of the view stays there.
    pub(super) fn update_rows(&mut self, ui: &Ui, document: &Document, metrics: TextMetrics) {
        let widths = &mut self.char_widths;
        let mut char_width = |character| widths.columns(ui, character, metrics);
        let known_size = self.rows.wrap_size();
        self.rows.update(document, known_size, &mut char_width);
        if known_size == self.wrap_size {
            return;
        }
        let line_height = f64::from(metrics.line_height);
        let top = self.scroll_y / line_height;
        let top_row = self.rows.row(document, top as usize);
        let top_offset = document.line_start(top_row.line) + top_row.columns.start;
        self.rows.update(document, self.wrap_size, &mut char_width);
        self.scroll_y = (self.rows.row_at(document, top_offset) as f64 + top.fract()) * line_height;
        self.widest_line = 0.0;
    }

    #[cfg(test)]
    pub fn first_visible_line(&self, line_height: f32) -> usize {
        self.rows.lines_above(self.scroll_y / f64::from(line_height)) as usize
    }

    pub(super) fn first_visible_row(&self, metrics: TextMetrics) -> usize {
        (self.scroll_y / f64::from(metrics.line_height)) as usize
    }

    /// Vertical screen position of a row's top edge.
    pub(super) fn row_top(&self, area: Rect, metrics: TextMetrics, row: usize) -> f32 {
        area.top() + (row as f64 * f64::from(metrics.line_height) - self.scroll_y) as f32
    }

    /// The last row can be scrolled up to the top of the view.
    pub(super) fn max_scroll_y(&self, metrics: TextMetrics) -> f64 {
        (self.rows.row_count() - 1) as f64 * f64::from(metrics.line_height)
    }

    pub(super) fn clamp_scroll(&mut self, metrics: TextMetrics, text_width: f32) {
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y(metrics));
        if self.wrap_size.is_some() {
            self.scroll_x = 0.0;
            return;
        }
        let space_after_text = metrics.char_width * 4.0;
        let max_x = (self.widest_line + space_after_text - text_width).max(0.0);
        self.scroll_x = self.scroll_x.clamp(0.0, max_x);
    }

    pub(super) fn apply_reveal(
        &mut self,
        document: &Document,
        metrics: TextMetrics,
        area: Rect,
        cursor_x: f32,
    ) {
        let Some(reveal) = self.reveal.take() else {
            return;
        };
        let line_height = f64::from(metrics.line_height);
        let view_height = f64::from(area.height());
        let row = self.rows.row_at(document, document.primary().head);
        let top = row as f64 * line_height;
        let is_visible = top >= self.scroll_y && top + line_height <= self.scroll_y + view_height;
        if !is_visible {
            self.scroll_y = match reveal {
                Reveal::Center => top - (view_height - line_height) / 2.0,
                Reveal::Nearest if top < self.scroll_y => top,
                Reveal::Nearest => top + line_height - view_height,
            };
        }
        let margin = metrics.char_width * 4.0;
        if cursor_x < self.scroll_x {
            self.scroll_x = (cursor_x - margin).max(0.0);
        } else if cursor_x + margin > self.scroll_x + area.width() {
            self.scroll_x = cursor_x + margin - area.width();
        }
        self.widest_line = self.widest_line.max(cursor_x);
    }
}

/// How wide characters are compared to the grid. Asking the fonts every time would be slow.
#[derive(Default)]
struct CharWidths {
    columns: HashMap<char, f32>,
}

impl CharWidths {
    fn columns(&mut self, ui: &Ui, character: char, metrics: TextMetrics) -> f32 {
        *self.columns.entry(character).or_insert_with(|| {
            ui.fonts_mut(|fonts| fonts.glyph_width(&fonts::code(metrics.font_size), character)) / metrics.char_width
        })
    }
}
