mod button;
mod list_row;
mod markdown;
mod page;
mod text_input;

pub use button::{icon_button, primary_button, toggle_icon_button};
pub use list_row::{ListRow, highlighted_text};
pub use markdown::show_markdown;
pub use page::{section_title, setting_row, show_page, switch};
pub use text_input::TextInput;

use eframe::egui::{Align2, Color32, Painter, Pos2};

use super::fonts;

pub fn paint_icon(painter: &Painter, center: Pos2, icon: char, size: f32, color: Color32) {
    painter.text(center, Align2::CENTER_CENTER, icon, fonts::icon(size), color);
}
