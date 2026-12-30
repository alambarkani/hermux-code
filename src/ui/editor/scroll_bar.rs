use std::ops::Range;

use eframe::egui::{Color32, CornerRadius, Id, Rect, Sense, Ui, pos2, vec2};

use crate::theme::ColorTheme;

const MIN_THUMB_LENGTH: f32 = 24.0;

/// A coloured mark in a vertical scroll bar, positioned by fractions of the content height.
pub struct ScrollBarMark {
    pub range: Range<f32>,
    pub color: Color32,
}

/// A draggable scroll bar for views that manage their own scrolling.
pub struct ScrollBar<'a> {
    pub id: Id,
    pub rect: Rect,
    pub is_vertical: bool,
    pub content_length: f64,
    pub view_length: f64,
    pub marks: &'a [ScrollBarMark],
}

impl ScrollBar<'_> {
    /// Draws the bar and returns the new offset while the user drags it.
    pub fn show(self, ui: &mut Ui, theme: &ColorTheme, offset: f64, is_view_hovered: bool) -> Option<f64> {
        let painter = ui.painter_at(self.rect);
        for mark in self.marks {
            let top = self.rect.top() + mark.range.start * self.rect.height();
            let height = ((mark.range.end - mark.range.start) * self.rect.height()).max(2.0);
            let rect = Rect::from_min_size(
                pos2(self.rect.center().x - 3.0, top),
                vec2(6.0, height),
            );
            painter.rect_filled(rect, CornerRadius::ZERO, mark.color);
        }
        let hidden = self.content_length - self.view_length;
        if hidden <= 0.5 {
            return None;
        }
        let track = if self.is_vertical { self.rect.height() } else { self.rect.width() };
        let thumb = ((self.view_length / self.content_length) as f32 * track)
            .max(MIN_THUMB_LENGTH)
            .min(track);
        let travel = track - thumb;
        let start = (offset / hidden).clamp(0.0, 1.0) as f32 * travel;
        let thumb_rect = if self.is_vertical {
            Rect::from_min_size(self.rect.min + vec2(0.0, start), vec2(self.rect.width(), thumb))
        } else {
            Rect::from_min_size(self.rect.min + vec2(start, 0.0), vec2(thumb, self.rect.height()))
        };

        let response = ui.interact(self.rect, self.id, Sense::click_and_drag());
        let grab_id = self.id.with("grab");
        let mut dragged_to = None;
        if let Some(pointer) = response.interact_pointer_pos() {
            let position = if self.is_vertical {
                pointer.y - self.rect.top()
            } else {
                pointer.x - self.rect.left()
            };
            if ui.input(|input| input.pointer.any_pressed()) {
                let is_on_thumb = thumb_rect.contains(pointer);
                let grab = if is_on_thumb { position - start } else { thumb / 2.0 };
                ui.data_mut(|data| data.insert_temp(grab_id, grab));
            }
            let grab: f32 = ui.data(|data| data.get_temp(grab_id)).unwrap_or(thumb / 2.0);
            if travel > 0.0 {
                let fraction = ((position - grab) / travel).clamp(0.0, 1.0);
                dragged_to = Some(f64::from(fraction) * hidden);
            }
        }

        let color = if dragged_to.is_some() {
            theme.color("scrollbarSlider.activeBackground")
        } else if response.hovered() {
            theme.color("scrollbarSlider.hoverBackground")
        } else {
            theme.color("scrollbarSlider.background").gamma_multiply(0.7)
        };
        if is_view_hovered || response.hovered() || dragged_to.is_some() {
            painter.rect_filled(thumb_rect.shrink(3.0), CornerRadius::same(4), color);
        }
        dragged_to
    }
}
