use eframe::egui::{Align2, Context, Label, Rect, RichText, ScrollArea, Ui};

use super::{Documentation, popup_area, popup_frame};
use crate::language::problems::Problem;
use crate::theme::ColorTheme;
use crate::ui::fonts;
use crate::ui::severity::{severity_color, severity_icon};

const MAX_WIDTH: f32 = 560.0;
const MAX_HEIGHT: f32 = 300.0;

/// Shows the problems and the explanation of a word next to it, and returns where.
pub fn show_explanation(
    context: &Context,
    theme: &ColorTheme,
    word: Rect,
    problems: &[Problem],
    mut text: Option<&mut Documentation>,
) -> Rect {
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
                ScrollArea::vertical().max_height(max_height).min_scrolled_height(max_height).show(ui, |ui| {
                    for problem in problems {
                        show_problem(ui, theme, problem);
                    }
                    if let Some(text) = &mut text {
                        if !problems.is_empty() {
                            ui.separator();
                        }
                        text.show(ui);
                    }
                });
            });
        })
        .response
        .rect
}

/// Messages are plain text, in which signs of Markdown mean nothing.
fn show_problem(ui: &mut Ui, theme: &ColorTheme, problem: &Problem) {
    ui.horizontal_top(|ui| {
        let icon = RichText::new(severity_icon(problem.severity)).font(fonts::icon(14.0));
        ui.label(icon.color(severity_color(problem.severity, theme)));
        ui.vertical(|ui| {
            ui.add(Label::new(&problem.message).selectable(true).wrap());
            if !problem.origin.is_empty() {
                ui.label(RichText::new(&problem.origin).small().color(theme.color("descriptionForeground")));
            }
        });
    });
}
