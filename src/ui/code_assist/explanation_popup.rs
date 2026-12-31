use eframe::egui::{Align2, Context, Rect, ScrollArea};

use super::{Documentation, popup_area, popup_frame};
use crate::theme::ColorTheme;

const MAX_WIDTH: f32 = 560.0;
const MAX_HEIGHT: f32 = 300.0;

/// Shows the explanation of a word next to it, and returns where.
pub fn show_explanation(context: &Context, theme: &ColorTheme, word: Rect, text: &mut Documentation) -> Rect {
    let has_room_above = word.top() - context.content_rect().top() > MAX_HEIGHT / 2.0;
    let (corner, pivot) = if has_room_above {
        (word.left_top(), Align2::LEFT_BOTTOM)
    } else {
        (word.left_bottom(), Align2::LEFT_TOP)
    };
    let max_height = if has_room_above { MAX_HEIGHT.min(word.top() - context.content_rect().top() - 24.0) } else { MAX_HEIGHT };
    popup_area("explanation", corner, pivot)
        .show(context, |ui| {
            popup_frame(context, theme).show(ui, |ui| {
                ui.set_max_width(MAX_WIDTH);
                ScrollArea::vertical().max_height(max_height).min_scrolled_height(max_height).show(ui, |ui| text.show(ui));
            });
        })
        .response
        .rect
}
