use eframe::egui::{Align, Layout, RichText, ScrollArea, Ui, vec2};

use crate::theme::ColorTheme;
use crate::ui::fonts;

const CONTENT_WIDTH: f32 = 640.0;

/// A scrolling tab with a centred column, such as the settings.
pub fn show_page(ui: &mut Ui, theme: &ColorTheme, id: &str, content: impl FnOnce(&mut Ui)) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, theme.color("editor.background"));
    ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
        let margin = ((ui.available_width() - CONTENT_WIDTH) / 2.0).max(16.0);
        ui.horizontal_top(|ui| {
            ui.add_space(margin);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - margin).min(CONTENT_WIDTH));
                ui.add_space(24.0);
                content(ui);
                ui.add_space(40.0);
            });
        });
    });
}

pub fn section_title(ui: &mut Ui, title: &str) {
    ui.add_space(24.0);
    ui.label(RichText::new(title).font(fonts::semibold(16.0)));
    ui.add_space(4.0);
}

/// A setting with its name and description on the left and its control on the right.
pub fn setting_row<R>(
    ui: &mut Ui,
    theme: &ColorTheme,
    name: &str,
    description: &str,
    control: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - 220.0);
            ui.label(name);
            ui.label(
                RichText::new(description)
                    .font(fonts::interface(12.0))
                    .color(theme.color("descriptionForeground")),
            );
        });
        ui.allocate_ui_with_layout(vec2(210.0, 28.0), Layout::right_to_left(Align::Center), control)
            .inner
    })
    .inner
}

pub fn switch(ui: &mut Ui, value: &mut bool) {
    let label = if *value { "On" } else { "Off" };
    ui.checkbox(value, label);
}
