pub mod explorer;
pub mod extensions;
mod match_list;
pub mod references;
pub mod search;
pub mod source_control;
pub mod terminal;

use eframe::egui::{Align, Layout, Rect, RichText, Ui, UiBuilder, vec2};

use super::{fonts, style};
use crate::theme::ColorTheme;

/// The title row of a side bar view with its buttons on the right.
pub fn header(ui: &mut Ui, theme: &ColorTheme, title: &str, buttons: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(style::PANEL_HEADER_HEIGHT);
        ui.add_space(12.0);
        ui.label(
            RichText::new(title)
                .font(fonts::semibold(12.0))
                .color(theme.color("sideBarTitle.foreground")),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
            ui.add_space(6.0);
            buttons(ui);
        });
    });
}

pub fn row_buttons(ui: &mut Ui, rect: Rect) -> Ui {
    let mut buttons = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    buttons.spacing_mut().item_spacing.x = 0.0;
    buttons
}

pub fn hint(ui: &mut Ui, theme: &ColorTheme, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - 12.0);
            ui.label(RichText::new(text).color(theme.color("descriptionForeground")));
        });
    });
    ui.add_space(8.0);
}
