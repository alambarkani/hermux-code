use eframe::egui::Rect;

use super::line_layout::TextMetrics;
use super::minimap::MinimapCache;
use super::mouse::MouseSelection;
use crate::editor::document::Document;
use crate::editor::find::FindState;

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
        self.scroll_x = other.scroll_x;
        self.scroll_y = other.scroll_y;
    }

    pub(super) fn first_visible_line(&self, metrics: TextMetrics) -> usize {
        (self.scroll_y / f64::from(metrics.line_height)) as usize
    }

    /// Vertical screen position of a line's top edge.
    pub(super) fn line_top(&self, area: Rect, metrics: TextMetrics, line: usize) -> f32 {
        area.top() + (line as f64 * f64::from(metrics.line_height) - self.scroll_y) as f32
    }

    /// The last line can be scrolled up to the top of the view.
    pub(super) fn max_scroll_y(document: &Document, metrics: TextMetrics) -> f64 {
        (document.line_count() - 1) as f64 * f64::from(metrics.line_height)
    }

    pub(super) fn clamp_scroll(&mut self, document: &Document, metrics: TextMetrics, text_width: f32) {
        self.scroll_y = self
            .scroll_y
            .clamp(0.0, Self::max_scroll_y(document, metrics));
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
        let line = document.line_of(document.primary().head);
        let top = line as f64 * line_height;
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
