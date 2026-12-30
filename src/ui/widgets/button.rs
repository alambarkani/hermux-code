use eframe::egui::{Color32, CornerRadius, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, Role};

use super::paint_icon;
use crate::theme::ColorTheme;
use crate::ui::fonts;

/// A square button that only shows an icon. The label is its tooltip and accessible name.
pub fn icon_button(ui: &mut Ui, theme: &ColorTheme, icon: char, label: &str) -> Response {
    show_icon_button(ui, theme, icon, label, false)
}

pub fn toggle_icon_button(ui: &mut Ui, theme: &ColorTheme, icon: char, label: &str, is_on: &mut bool) -> Response {
    let mut response = show_icon_button(ui, theme, icon, label, *is_on);
    if response.clicked() {
        *is_on = !*is_on;
        response.mark_changed();
    }
    response
}

fn show_icon_button(ui: &mut Ui, theme: &ColorTheme, icon: char, label: &str, is_on: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    if ui.is_rect_visible(rect) {
        let radius = CornerRadius::same(4);
        if is_on {
            ui.painter().rect(
                rect.shrink(1.0),
                radius,
                theme.color("inputOption.activeBackground"),
                Stroke::new(1.0, theme.color("inputOption.activeBorder")),
                StrokeKind::Inside,
            );
        } else if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, radius, theme.color("list.hoverBackground"));
        }
        let color = if !ui.is_enabled() {
            theme.color("disabledForeground")
        } else if is_on {
            theme.color("inputOption.activeForeground")
        } else if response.hovered() {
            theme.color("foreground")
        } else {
            theme.color("icon.foreground")
        };
        paint_icon(ui.painter(), rect.center(), icon, 16.0, color);
    }
    response.on_hover_text(label)
}

/// The one highlighted button of a view, such as Commit.
pub fn primary_button(ui: &mut Ui, theme: &ColorTheme, label: &str, size: Vec2) -> Response {
    let text = RichText::new(label)
        .font(fonts::interface(13.0))
        .color(theme.color("button.foreground"));
    let button = eframe::egui::Button::new(text)
        .fill(theme.color("button.background"))
        .stroke(Stroke::new(1.0, Color32::TRANSPARENT))
        .min_size(size);
    ui.add(button)
}
