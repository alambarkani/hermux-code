use eframe::egui::{Frame, Id, Key, Modifiers, Response, TextEdit, Ui, Vec2};

use crate::theme::ColorTheme;
use crate::ui::{fonts, style};

/// A bordered single-line text field with optional buttons inside its right end.
pub struct TextInput<'a> {
    id: Id,
    text: &'a mut String,
    hint: &'a str,
    width: f32,
    trailing_buttons: usize,
    is_focus_requested: bool,
}

pub struct TextInputResponse {
    pub response: Response,
    pub submitted: bool,
}

impl<'a> TextInput<'a> {
    pub fn new(id: Id, text: &'a mut String, hint: &'a str) -> Self {
        Self {
            id,
            text,
            hint,
            width: f32::INFINITY,
            trailing_buttons: 0,
            is_focus_requested: false,
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn trailing_buttons(mut self, count: usize) -> Self {
        self.trailing_buttons = count;
        self
    }

    /// Focuses the field and selects its text, ready to be replaced.
    pub fn request_focus(mut self, is_requested: bool) -> Self {
        self.is_focus_requested = is_requested;
        self
    }

    pub fn show(self, ui: &mut Ui, theme: &ColorTheme, trailing: impl FnOnce(&mut Ui)) -> TextInputResponse {
        let is_focused = ui.memory(|memory| memory.has_focus(self.id));
        let width = self.width.min(ui.available_width());
        let submitted = is_focused && ui.input(|input| input.key_pressed(Key::Enter) && input.modifiers == Modifiers::NONE);
        let selects_all = self.is_focus_requested;
        let output = style::input_frame(theme, is_focused)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let inner_width = width - 14.0;
                    ui.set_width(inner_width);
                    let output = TextEdit::singleline(self.text)
                        .id(self.id)
                        .hint_text(eframe::egui::RichText::new(self.hint).color(theme.color("input.placeholderForeground")))
                        .font(fonts::interface(13.0))
                        .frame(Frame::NONE)
                        .margin(Vec2::ZERO)
                        .desired_width(inner_width - self.trailing_buttons as f32 * 22.0)
                        .show(ui);
                    trailing(ui);
                    output
                })
                .inner
            })
            .inner;
        let response = output.response.response.clone();
        if selects_all {
            response.request_focus();
            let mut state = output.state;
            let end = eframe::egui::text::CCursor::new(self.text.chars().count());
            let range = eframe::egui::text::CCursorRange::two(eframe::egui::text::CCursor::default(), end);
            state.cursor.set_char_range(Some(range));
            state.store(ui.ctx(), self.id);
        }
        if submitted {
            // The text field gives up the keyboard on Enter, but most uses continue typing.
            response.request_focus();
        }
        TextInputResponse { response, submitted }
    }
}
