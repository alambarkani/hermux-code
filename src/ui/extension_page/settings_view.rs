use std::collections::HashMap;

use eframe::egui::{ComboBox, DragValue, Response, RichText, TextEdit, Ui};
use serde_json::{Value, json};

use crate::app::action::Action;
use crate::extensions::Extension;
use crate::extensions::settings::{ExtensionSettings, SettingDefinition};
use crate::theme::ColorTheme;
use crate::ui::widgets::{setting_row, switch};

/// Shows the settings of an extension.
#[derive(Default)]
pub struct SettingsView {
    /// Values that are still being typed or dragged. A change restarts the programs of the
    /// extension, so it has to wait until it is complete.
    unfinished: HashMap<String, Value>,
}

impl SettingsView {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        extension: Option<&Extension>,
        settings: &ExtensionSettings,
        actions: &mut Vec<Action>,
    ) {
        let quiet = |text: &str| RichText::new(text).color(theme.color("descriptionForeground"));
        let Some(extension) = extension else {
            ui.label(quiet("Install this extension to change its settings."));
            return;
        };
        if extension.settings.is_empty() {
            ui.label(quiet("This extension has no settings."));
            return;
        }
        let id = extension.folder_name();
        for definition in &extension.settings {
            let current = settings.value(&id, definition);
            let mut value = self.unfinished.remove(&definition.key).unwrap_or_else(|| current.clone());
            let is_unfinished = setting_row(ui, theme, &definition.title, &definition.description, |ui| {
                show_control(ui, definition, &mut value)
            });
            if value == *current {
                continue;
            }
            if is_unfinished {
                self.unfinished.insert(definition.key.clone(), value);
            } else {
                actions.push(Action::ChangeExtensionSetting { id: id.clone(), key: definition.key.clone(), value });
            }
        }
        if settings.is_changed(&id) {
            ui.add_space(16.0);
            if ui.link("Reset to Defaults").clicked() {
                actions.push(Action::ResetExtensionSettings(id));
            }
        }
    }
}

/// Returns whether the user is still busy with the control.
fn show_control(ui: &mut Ui, definition: &SettingDefinition, value: &mut Value) -> bool {
    let is_whole = definition.default.is_i64() || definition.default.is_u64();
    match value {
        Value::Bool(is_on) => {
            switch(ui, is_on);
            false
        }
        Value::String(text) if definition.choices.is_empty() => {
            is_busy(&ui.add(TextEdit::singleline(text).id_salt(&definition.key).desired_width(200.0)))
        }
        Value::String(text) => {
            show_choices(ui, definition, text);
            false
        }
        Value::Number(number) => {
            let mut shown = number.as_f64().unwrap_or_default();
            let decimals = if is_whole { 0 } else { 3 };
            let response = ui.add(DragValue::new(&mut shown).max_decimals(decimals).speed(0.1));
            if response.changed() {
                *value = if is_whole { json!(shown.round() as i64) } else { json!(shown) };
            }
            is_busy(&response)
        }
        // The manifest is refused if it has settings of other kinds.
        _ => false,
    }
}

fn is_busy(response: &Response) -> bool {
    response.has_focus() || response.dragged()
}

fn show_choices(ui: &mut Ui, definition: &SettingDefinition, value: &mut String) {
    let selected = definition.choices.iter().find(|choice| choice.value == *value);
    ComboBox::from_id_salt(&definition.key)
        .selected_text(selected.map_or(value.as_str(), |choice| &choice.label))
        .width(160.0)
        .show_ui(ui, |ui| {
            for choice in &definition.choices {
                ui.selectable_value(value, choice.value.clone(), &choice.label);
            }
        });
}
