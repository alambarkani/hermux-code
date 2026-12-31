//! What appears next to the cursor to help with writing code.

mod documentation;
mod explanation_popup;
mod parameter_popup;
mod suggestion_popup;

pub use documentation::Documentation;
pub use explanation_popup::show_explanation;
pub use parameter_popup::show_parameters;
pub use suggestion_popup::{SuggestionPopup, VISIBLE_ROWS};

use eframe::egui::{Align2, Area, Context, Frame, Id, Margin, Order, Pos2};

use super::style;
use crate::theme::ColorTheme;

fn popup_area(id: &str, corner: Pos2, pivot: Align2) -> Area {
    Area::new(Id::unique(id)).order(Order::Foreground).pivot(pivot).fixed_pos(corner)
}

fn popup_frame(context: &Context, theme: &ColorTheme) -> Frame {
    style::card(theme, theme.color("editorHoverWidget.background"))
        .shadow(context.global_style().visuals.popup_shadow)
        .inner_margin(Margin::symmetric(10, 8))
}
