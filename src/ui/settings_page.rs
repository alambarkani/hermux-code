use eframe::egui::{Align, ComboBox, DragValue, Layout, RichText, ScrollArea, TextEdit, Ui, vec2};

use super::fonts;
use crate::app::action::Action;
use crate::app::command::Command;
use crate::settings::Settings;
use crate::theme::{ColorTheme, ThemeKind};

const CONTENT_WIDTH: f32 = 640.0;

pub fn show(ui: &mut Ui, theme: &ColorTheme, settings: &Settings, actions: &mut Vec<Action>) {
    let rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(rect, 0.0, theme.color("editor.background"));
    let mut changed = settings.clone();
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let margin = ((ui.available_width() - CONTENT_WIDTH) / 2.0).max(16.0);
        ui.horizontal_top(|ui| {
            ui.add_space(margin);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - margin).min(CONTENT_WIDTH));
                ui.add_space(24.0);
                ui.label(RichText::new("Settings").font(fonts::semibold(22.0)));
                show_appearance(ui, theme, &mut changed);
                show_editor(ui, theme, &mut changed);
                show_files(ui, theme, &mut changed);
                show_terminal(ui, theme, &mut changed);
                show_updates(ui, theme, &mut changed);
                ui.add_space(16.0);
                if ui.link("Edit settings.json").clicked() {
                    actions.push(Action::Run(Command::OpenSettingsFile));
                }
                ui.add_space(40.0);
            });
        });
    });
    if changed != *settings {
        actions.push(Action::ChangeSettings(Box::new(changed)));
    }
}

fn show_appearance(ui: &mut Ui, theme: &ColorTheme, settings: &mut Settings) {
    section(ui, "Appearance");
    row(ui, theme, "Color Theme", "Colors of the window and of code.", |ui| {
        ComboBox::from_id_salt("theme")
            .selected_text(settings.theme.label())
            .width(160.0)
            .show_ui(ui, |ui| {
                for kind in ThemeKind::ALL {
                    ui.selectable_value(&mut settings.theme, kind, kind.label());
                }
            });
    });
}

fn show_editor(ui: &mut Ui, theme: &ColorTheme, settings: &mut Settings) {
    section(ui, "Text Editor");
    row(ui, theme, "Font Size", "Size of code in points.", |ui| {
        ui.add(DragValue::new(&mut settings.editor_font_size).range(6.0..=60.0).speed(0.1));
    });
    row(ui, theme, "Tab Size", "How many spaces a tab is wide.", |ui| {
        ui.add(DragValue::new(&mut settings.tab_size).range(1..=16).speed(0.05));
    });
    let switches: [(&str, &str, &mut bool); 5] = [
        ("Insert Spaces", "The Tab key inserts spaces instead of a tab character.", &mut settings.insert_spaces),
        ("Detect Indentation", "Use the indentation found in a file when opening it.", &mut settings.detect_indentation),
        ("Minimap", "Show an overview of the file next to the scroll bar.", &mut settings.minimap),
        ("Breadcrumbs", "Show the path and the current symbol above the text.", &mut settings.breadcrumbs),
        ("Indentation Guides", "Draw thin lines at each indentation level.", &mut settings.indent_guides),
    ];
    for (name, description, value) in switches {
        switch_row(ui, theme, name, description, value);
    }
}

fn show_files(ui: &mut Ui, theme: &ColorTheme, settings: &mut Settings) {
    section(ui, "Files");
    let switches: [(&str, &str, &mut bool); 3] = [
        ("Auto Save", "Save files one second after the last change.", &mut settings.auto_save),
        ("Trim Trailing Whitespace", "Remove spaces at line ends when saving.", &mut settings.trim_trailing_whitespace),
        ("Restore Session", "Open the last folder and files again at startup.", &mut settings.restore_session),
    ];
    for (name, description, value) in switches {
        switch_row(ui, theme, name, description, value);
    }
}

fn show_terminal(ui: &mut Ui, theme: &ColorTheme, settings: &mut Settings) {
    section(ui, "Terminal");
    row(ui, theme, "Font Size", "Size of terminal text in points.", |ui| {
        ui.add(DragValue::new(&mut settings.terminal_font_size).range(6.0..=60.0).speed(0.1));
    });
    row(ui, theme, "Shell", "Program for new terminals. Leave empty for PowerShell.", |ui| {
        ui.add(TextEdit::singleline(&mut settings.terminal_shell).hint_text("Default").desired_width(200.0));
    });
}

fn show_updates(ui: &mut Ui, theme: &ColorTheme, settings: &mut Settings) {
    section(ui, "Updates");
    let description = "Ask GitHub for a new version every few hours. Nothing is installed without you.";
    switch_row(ui, theme, "Check for Updates", description, &mut settings.check_for_updates);
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(24.0);
    ui.label(RichText::new(title).font(fonts::semibold(16.0)));
    ui.add_space(4.0);
}

fn switch_row(ui: &mut Ui, theme: &ColorTheme, name: &str, description: &str, value: &mut bool) {
    row(ui, theme, name, description, |ui| {
        let label = if *value { "On" } else { "Off" };
        ui.checkbox(value, label);
    });
}

fn row(ui: &mut Ui, theme: &ColorTheme, name: &str, description: &str, control: impl FnOnce(&mut Ui)) {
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
        ui.allocate_ui_with_layout(vec2(210.0, 28.0), Layout::right_to_left(Align::Center), control);
    });
}
