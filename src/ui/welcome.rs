use std::path::PathBuf;

use eframe::egui::{Align2, Color32, CornerRadius, Rect, RichText, TextureHandle, Ui, UiBuilder, pos2, vec2};

use super::fonts;
use crate::app::action::Action;
use crate::app::command::Command;
use crate::app::keymap::Keymap;
use crate::theme::ColorTheme;

/// Shown in an editor area without tabs: the logo with the most useful shortcuts.
pub fn show(
    ui: &mut Ui,
    theme: &ColorTheme,
    keymap: &Keymap,
    logo: &TextureHandle,
    has_folder: bool,
    recent: &[PathBuf],
    actions: &mut Vec<Action>,
) {
    let area = ui.available_rect_before_wrap();
    ui.painter()
        .rect_filled(area, CornerRadius::same(super::style::CARD_RADIUS), theme.color("editor.background"));
    let content = Align2::CENTER_CENTER.align_size_within_rect(vec2(320.0, 380.0), area);
    let mut ui = ui.new_child(UiBuilder::new().max_rect(content));
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(96.0, 96.0), eframe::egui::Sense::hover());
        let whole_image = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter()
            .image(logo.id(), rect, whole_image, Color32::WHITE.gamma_multiply(0.55));
        ui.add_space(24.0);
    });
    let commands: &[Command] = if has_folder {
        &[Command::CommandPalette, Command::QuickOpen, Command::FindInFiles, Command::ToggleTerminal, Command::OpenSettings]
    } else {
        &[Command::OpenFolder, Command::OpenFile, Command::NewFile, Command::CommandPalette, Command::OpenSettings]
    };
    for command in commands {
        ui.horizontal(|ui| {
            let link = ui.link(RichText::new(command.menu_label().trim_end_matches('…')));
            if link.clicked() {
                actions.push(Action::Run(*command));
            }
            ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(keymap.label(*command).unwrap_or_default())
                        .font(fonts::interface(12.0))
                        .color(theme.color("descriptionForeground")),
                );
            });
        });
        ui.add_space(4.0);
    }
    if !has_folder && !recent.is_empty() {
        ui.add_space(12.0);
        ui.label(RichText::new("Recent").font(fonts::semibold(13.0)));
        for folder in recent.iter().take(5) {
            let name = folder
                .file_name()
                .map_or_else(|| folder.display().to_string(), |name| name.to_string_lossy().into_owned());
            if ui.link(name).on_hover_text(folder.display().to_string()).clicked() {
                actions.push(Action::OpenFolder(folder.clone()));
            }
        }
    }
}
