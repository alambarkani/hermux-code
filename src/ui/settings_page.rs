use eframe::egui::{ComboBox, DragValue, RichText, TextEdit, Ui};

use super::fonts;
use super::widgets::{section_title, setting_row, show_page, switch};
use crate::app::action::Action;
use crate::app::command::Command;
use crate::editor::text_encoding::TextEncoding;
use crate::settings::Settings;
use crate::theme::{ColorTheme, ThemeKind};

pub fn show(ui: &mut Ui, theme: &ColorTheme, settings: &Settings, actions: &mut Vec<Action>) {
    let mut changed = settings.clone();
    show_page(ui, theme, "settings", |ui| {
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
    });
    if changed != *settings {
        actions.push(Action::ChangeSettings(Box::new(changed)));
    }
}

fn show_appearance(ui: &mut Ui, theme: &ColorTheme, settings: &mut Settings) {
    section_title(ui, "Appearance");
    setting_row(ui, theme, "Color Theme", "Colors of the window and of code.", |ui| {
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
    section_title(ui, "Text Editor");
    setting_row(ui, theme, "Font Size", "Size of code in points.", |ui| {
        ui.add(DragValue::new(&mut settings.editor_font_size).range(6.0..=60.0).speed(0.1));
    });
    setting_row(ui, theme, "Tab Size", "How many spaces a tab is wide.", |ui| {
        ui.add(DragValue::new(&mut settings.tab_size).range(1..=16).speed(0.05));
    });
    let switches: [(&str, &str, &mut bool); 6] = [
        ("Insert Spaces", "The Tab key inserts spaces instead of a tab character.", &mut settings.insert_spaces),
        ("Detect Indentation", "Use the indentation found in a file when opening it.", &mut settings.detect_indentation),
        ("Word Wrap", "Continue long lines in the next row instead of scrolling sideways.", &mut settings.word_wrap),
        ("Minimap", "Show an overview of the file next to the scroll bar.", &mut settings.minimap),
        ("Breadcrumbs", "Show the path and the current symbol above the text.", &mut settings.breadcrumbs),
        ("Indentation Guides", "Draw thin lines at each indentation level.", &mut settings.indent_guides),
    ];
    for (name, description, value) in switches {
        switch_row(ui, theme, name, description, value);
    }
}

fn show_files(ui: &mut Ui, theme: &ColorTheme, settings: &mut Settings) {
    section_title(ui, "Files");
    let switches: [(&str, &str, &mut bool); 5] = [
        ("Auto Save", "Save files one second after the last change.", &mut settings.auto_save),
        ("Format on Save", "Let the language server lay out the code when you save. Auto Save leaves it as it is.", &mut settings.format_on_save),
        ("Trim Trailing Whitespace", "Remove spaces at line ends when saving.", &mut settings.trim_trailing_whitespace),
        ("Show Hidden Files", "Also list files that extensions hide, such as the .meta files of Unity projects.", &mut settings.show_hidden_files),
        ("Restore Session", "Open the last folder and files again at startup.", &mut settings.restore_session),
    ];
    for (name, description, value) in switches {
        switch_row(ui, theme, name, description, value);
    }
    setting_row(ui, theme, "Fallback Encoding", "For files that are neither UTF-8 nor UTF-16.", |ui| {
        let label = |encoding: TextEncoding| format!("{} ({})", encoding.region(), encoding.name());
        ComboBox::from_id_salt("fallback-encoding")
            .selected_text(label(settings.fallback_encoding))
            .width(240.0)
            .show_ui(ui, |ui| {
                for encoding in TextEncoding::code_pages() {
                    ui.selectable_value(&mut settings.fallback_encoding, encoding, label(encoding));
                }
            });
    });
}

fn show_terminal(ui: &mut Ui, theme: &ColorTheme, settings: &mut Settings) {
    section_title(ui, "Terminal");
    setting_row(ui, theme, "Font Size", "Size of terminal text in points.", |ui| {
        ui.add(DragValue::new(&mut settings.terminal_font_size).range(6.0..=60.0).speed(0.1));
    });
    setting_row(ui, theme, "Shell", "Program for new terminals. Leave empty for PowerShell.", |ui| {
        ui.add(TextEdit::singleline(&mut settings.terminal_shell).hint_text("Default").desired_width(200.0));
    });
}

fn show_updates(ui: &mut Ui, theme: &ColorTheme, settings: &mut Settings) {
    section_title(ui, "Updates");
    let description = "Ask GitHub for a new version every few hours. Nothing is installed without you.";
    switch_row(ui, theme, "Check for Updates", description, &mut settings.check_for_updates);
}

fn switch_row(ui: &mut Ui, theme: &ColorTheme, name: &str, description: &str, value: &mut bool) {
    setting_row(ui, theme, name, description, |ui| switch(ui, value));
}
