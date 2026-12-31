use eframe::egui::text::LayoutJob;
use eframe::egui::{Align2, Context, Label, Rect, ScrollArea, Stroke, TextFormat};

use super::{Documentation, popup_area, popup_frame};
use crate::language::code_info::ParameterHints;
use crate::theme::ColorTheme;
use crate::ui::fonts;

const MAX_WIDTH: f32 = 560.0;
const MAX_DOCUMENTATION_HEIGHT: f32 = 100.0;
const MIN_ROOM_ABOVE: f32 = 60.0;

/// Shows a signature above the cursor, where it leaves room for suggestions below.
pub fn show_parameters(
    context: &Context,
    theme: &ColorTheme,
    cursor: Rect,
    hints: &ParameterHints,
    documentation: &mut Documentation,
) {
    let has_room_above = cursor.top() - context.content_rect().top() > MIN_ROOM_ABOVE;
    let (corner, pivot) = if has_room_above {
        (cursor.left_top(), Align2::LEFT_BOTTOM)
    } else {
        (cursor.left_bottom(), Align2::LEFT_TOP)
    };
    popup_area("parameter-hints", corner, pivot).interactable(false).show(context, |ui| {
        popup_frame(context, theme).show(ui, |ui| {
            ui.set_max_width(MAX_WIDTH);
            ui.add(Label::new(signature_text(hints, theme)).wrap());
            if !documentation.is_empty() {
                ui.separator();
                ScrollArea::vertical()
                    .max_height(MAX_DOCUMENTATION_HEIGHT)
                    .min_scrolled_height(MAX_DOCUMENTATION_HEIGHT)
                    .show(ui, |ui| documentation.show(ui));
            }
        });
    });
}

fn signature_text(hints: &ParameterHints, theme: &ColorTheme) -> LayoutJob {
    let current = hints.current_parameter.clone().unwrap_or(0..0);
    let highlight = theme.color("list.highlightForeground");
    let plain = TextFormat::simple(fonts::code(12.5), theme.color("editorWidget.foreground"));
    let emphasized = TextFormat { color: highlight, underline: Stroke::new(1.0, highlight), ..plain.clone() };
    let mut job = LayoutJob::default();
    job.append(&hints.signature[..current.start], 0.0, plain.clone());
    job.append(&hints.signature[current.clone()], 0.0, emphasized);
    job.append(&hints.signature[current.end..], 0.0, plain);
    job
}
