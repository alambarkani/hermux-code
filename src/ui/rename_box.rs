use eframe::egui::{
    Align2, Area, Color32, Context, Id, Key, Margin, Modifiers, Order, RichText, Stroke, Ui, Vec2, vec2,
};

use super::widgets::{TextInput, primary_button};
use super::{fonts, style};
use crate::theme::ColorTheme;

const WIDTH: f32 = 480.0;
const BUTTON_SIZE: Vec2 = vec2(80.0, 24.0);

/// Asks for the new name of a symbol. Whether the name is allowed is up to the language server.
pub struct RenameBox {
    old_name: String,
    new_name: String,
    needs_focus: bool,
    is_waiting: bool,
    error: Option<String>,
}

pub enum RenameBoxResult {
    Open,
    Dismissed,
    Submitted(String),
}

impl RenameBox {
    pub fn new(name: String) -> Self {
        Self {
            new_name: name.clone(),
            old_name: name,
            needs_focus: true,
            is_waiting: false,
            error: None,
        }
    }

    #[cfg(test)]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Lets the user try again after a failed rename.
    pub fn show_error(&mut self, error: String) {
        self.error = Some(error);
        self.is_waiting = false;
        self.needs_focus = true;
    }

    pub fn show(&mut self, context: &Context, theme: &ColorTheme) -> RenameBoxResult {
        if context.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            return RenameBoxResult::Dismissed;
        }
        let frame = style::card(theme, theme.color("quickInput.background"))
            .stroke(Stroke::new(1.0, theme.color("commandCenter.activeBorder")))
            .shadow(context.global_style().visuals.popup_shadow)
            .inner_margin(Margin::same(6));
        let mut is_submitted = false;
        let area = Area::new(Id::unique("rename-box"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 6.0))
            .show(context, |ui| {
                frame.show(ui, |ui| {
                    ui.set_width(WIDTH.min(context.content_rect().width() - 40.0));
                    is_submitted = self.show_content(ui, theme);
                });
            });
        let clicked_outside = context.input(|input| {
            let position = input.pointer.interact_pos();
            input.pointer.any_pressed() && position.is_some_and(|position| !area.response.rect.contains(position))
        });
        if clicked_outside {
            return RenameBoxResult::Dismissed;
        }
        let new_name = self.new_name.trim();
        if !is_submitted || new_name.is_empty() {
            return RenameBoxResult::Open;
        }
        if new_name == self.old_name {
            return RenameBoxResult::Dismissed;
        }
        self.is_waiting = true;
        self.error = None;
        RenameBoxResult::Submitted(new_name.to_owned())
    }

    /// Returns whether the name was submitted.
    fn show_content(&mut self, ui: &mut Ui, theme: &ColorTheme) -> bool {
        let is_waiting = self.is_waiting;
        let is_submitted = ui
            .add_enabled_ui(!is_waiting, |ui| {
                ui.horizontal(|ui| {
                    let hint = format!("New name for {}", self.old_name);
                    let input_width = ui.available_width() - BUTTON_SIZE.x - ui.spacing().item_spacing.x;
                    let input = TextInput::new(Id::unique("rename-box-text"), &mut self.new_name, &hint)
                        .width(input_width)
                        .request_focus(std::mem::take(&mut self.needs_focus))
                        .show(ui, theme, |_| {});
                    if input.response.changed() {
                        self.error = None;
                    }
                    let label = if is_waiting { "Renaming…" } else { "Rename" };
                    input.submitted || primary_button(ui, theme, label, BUTTON_SIZE).clicked()
                })
                .inner
            })
            .inner;
        if let Some(error) = &self.error {
            note(ui, error, theme.color("list.warningForeground"));
        }
        is_submitted
    }
}

fn note(ui: &mut Ui, text: &str, color: Color32) {
    ui.label(RichText::new(text).font(fonts::interface(12.0)).color(color));
}
