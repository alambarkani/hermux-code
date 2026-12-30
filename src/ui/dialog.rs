use eframe::egui::{Align, Button, Context, Id, Key, Layout, Margin, Modal, RichText, Stroke, vec2};

use super::widgets::primary_button;
use super::{fonts, style};
use crate::app::action::Action;
use crate::theme::ColorTheme;

pub struct DialogChoice {
    pub label: String,
    pub action: Option<Action>,
}

impl DialogChoice {
    pub fn new(label: impl Into<String>, action: Action) -> Self {
        Self {
            label: label.into(),
            action: Some(action),
        }
    }

    pub fn cancel() -> Self {
        Self {
            label: "Cancel".to_owned(),
            action: None,
        }
    }
}

/// A question that has to be answered first. The first choice is the highlighted one.
pub struct Dialog {
    pub title: String,
    pub detail: String,
    pub choices: Vec<DialogChoice>,
}

impl Dialog {
    /// Returns the answer once there is one. Escape and clicks outside count as cancelling.
    pub fn show(&mut self, context: &Context, theme: &ColorTheme) -> Option<DialogChoice> {
        let mut answer = None;
        let frame = style::card(theme, theme.color("editorWidget.background"))
            .stroke(Stroke::new(1.0, theme.color("editorWidget.border")))
            .inner_margin(Margin::same(20));
        let modal = Modal::new(Id::unique("dialog")).frame(frame).show(context, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(&self.title).font(fonts::semibold(15.0)));
            ui.add_space(6.0);
            ui.label(RichText::new(&self.detail).color(theme.color("descriptionForeground")));
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (index, choice) in self.choices.iter().enumerate() {
                    let size = vec2(80.0, 28.0);
                    let response = if index == 0 {
                        primary_button(ui, theme, &choice.label, size)
                    } else {
                        ui.add(Button::new(&choice.label).min_size(size))
                    };
                    if index == 0 && ui.memory(|memory| memory.focused().is_none()) {
                        response.request_focus();
                    }
                    if response.clicked() {
                        answer = Some(index);
                    }
                }
            });
        });
        let is_dismissed = modal.should_close() || context.input(|input| input.key_pressed(Key::Escape));
        if let Some(index) = answer {
            Some(self.choices.swap_remove(index))
        } else if is_dismissed {
            Some(DialogChoice::cancel())
        } else {
            None
        }
    }
}
