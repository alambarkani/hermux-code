use eframe::egui::{Align, Button, EventFilter, Id, Layout, RichText, Sense, Ui, vec2};

use super::widgets::{TextInput, icon_button, section_title, show_page};
use super::{fonts, icons, style};
use crate::app::action::Action;
use crate::app::command::Command;
use crate::app::keymap::Keymap;
use crate::app::shortcut::Shortcut;
use crate::app::shortcut_recording::ShortcutRecording;
use crate::theme::ColorTheme;

const MIN_NAME_WIDTH: f32 = 100.0;
const SHORTCUTS_WIDTH: f32 = 260.0;
const SHORTCUT_HEIGHT: f32 = 24.0;
const SHORTCUT_BUTTON_WIDTH: f32 = 130.0;
const NAMED_CONFLICTS: usize = 2;

/// Lists all commands with their shortcuts, which can be changed here.
#[derive(Default)]
pub struct ShortcutsPage {
    filter: String,
    has_been_shown: bool,
}

impl ShortcutsPage {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        theme: &ColorTheme,
        keymap: &Keymap,
        recording: Option<&ShortcutRecording>,
        actions: &mut Vec<Action>,
    ) {
        show_page(ui, theme, "shortcuts", |ui| {
            ui.label(RichText::new("Keyboard Shortcuts").font(fonts::semibold(22.0)));
            note(ui, theme, "Click a shortcut to change it, or the plus sign to add another one.");
            ui.add_space(12.0);
            let is_new = !std::mem::replace(&mut self.has_been_shown, true);
            TextInput::new(Id::unique("shortcuts-filter"), &mut self.filter, "Search by name or shortcut")
                .request_focus(is_new)
                .show(ui, theme, |_| {});
            let commands: Vec<Command> =
                Command::ALL.iter().copied().filter(|command| matches(&self.filter, *command, keymap)).collect();
            if commands.is_empty() {
                ui.add_space(12.0);
                note(ui, theme, "No command matches your search.");
            }
            for section in commands.chunk_by(|command, next| command.category() == next.category()) {
                section_title(ui, section[0].category());
                for command in section.iter().copied() {
                    let recording = recording.filter(|recording| recording.command() == command);
                    CommandRow { theme, keymap, command, recording }.show(ui, actions);
                }
            }
            ui.add_space(16.0);
            if ui.link("Edit shortcuts.json").clicked() {
                actions.push(Action::Run(Command::OpenShortcutsFile));
            }
        });
    }
}

/// Whether the name has all words of the filter, or a shortcut has the filter in it.
fn matches(filter: &str, command: Command, keymap: &Keymap) -> bool {
    let filter = filter.trim().to_lowercase();
    let label = command.label().to_lowercase();
    let mut shortcuts = keymap.shortcuts(command).iter();
    filter.split_whitespace().all(|word| label.contains(word))
        || shortcuts.any(|shortcut| shortcut.label().to_lowercase().contains(&filter))
}

struct CommandRow<'a> {
    theme: &'a ColorTheme,
    keymap: &'a Keymap,
    command: Command,
    /// Set while a shortcut of this command is recorded.
    recording: Option<&'a ShortcutRecording>,
}

impl CommandRow<'_> {
    fn show(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                let width = ui.available_width() - SHORTCUTS_WIDTH - ui.spacing().item_spacing.x;
                ui.set_width(width.max(MIN_NAME_WIDTH));
                ui.add_space(4.0);
                ui.label(self.command.menu_label())
                    .on_hover_text(format!("{} in shortcuts.json", self.command.file_key()));
                self.show_notes(ui);
            });
            ui.vertical(|ui| {
                ui.set_width(SHORTCUTS_WIDTH);
                ui.spacing_mut().item_spacing.y = 4.0;
                if self.command.is_handled_by_clipboard() {
                    self.show_fixed_shortcuts(ui);
                } else {
                    self.show_shortcuts(ui, actions);
                }
            });
        });
    }

    fn show_notes(&self, ui: &mut Ui) {
        if self.command.is_handled_by_clipboard() {
            note(ui, self.theme, "These keys cannot be changed.");
        }
        let Some(recording) = self.recording else {
            for shortcut in self.keymap.shortcuts(self.command) {
                self.show_conflicts(ui, *shortcut);
            }
            return;
        };
        note(ui, self.theme, "Press a shortcut, or two in a row. Enter saves, Escape cancels.");
        if let Some(problem) = recording.problem() {
            warning(ui, self.theme, problem);
        } else if let Some(recorded) = recording.recorded() {
            self.show_conflicts(ui, recorded);
        }
    }

    fn show_conflicts(&self, ui: &mut Ui, shortcut: Shortcut) {
        let conflicts = self.keymap.conflicts(self.command, shortcut);
        let name = |command: Command| command.label().trim_end_matches('…').to_owned();
        let shortcut = shortcut.label();
        if let Some(first) = conflicts.iter().find(|conflict| conflict.goes_first) {
            warning(ui, self.theme, &format!("{shortcut} is also used by {}, which goes first.", name(first.command)));
        } else if !conflicts.is_empty() {
            let names: Vec<String> =
                conflicts.iter().take(NAMED_CONFLICTS).map(|conflict| name(conflict.command)).collect();
            let more = match conflicts.len() - names.len() {
                0 => String::new(),
                count => format!(" and {count} more"),
            };
            warning(ui, self.theme, &format!("{shortcut} is also used by {}{more}.", names.join(", ")));
        }
    }

    fn show_fixed_shortcuts(&self, ui: &mut Ui) {
        for shortcut in self.keymap.shortcuts(self.command) {
            ui.horizontal(|ui| ui.add_enabled(false, shortcut_button(*shortcut)));
        }
    }

    fn show_shortcuts(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let shortcuts = self.keymap.shortcuts(self.command);
        let mut lines: Vec<Option<Shortcut>> = shortcuts.iter().copied().map(Some).collect();
        // Another shortcut is recorded below the existing ones.
        if shortcuts.is_empty() || self.recording.is_some_and(|recording| recording.replaced().is_none()) {
            lines.push(None);
        }
        for (index, shortcut) in lines.into_iter().enumerate() {
            ui.horizontal(|ui| {
                ui.set_min_height(SHORTCUT_HEIGHT);
                match (self.recording, shortcut) {
                    (Some(recording), _) if recording.replaced() == shortcut => show_recorder(ui, self.theme, recording),
                    (_, Some(shortcut)) => self.show_shortcut(ui, shortcut, actions),
                    (_, None) => {}
                }
                if index == 0 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.show_buttons(ui, actions));
                }
            });
        }
    }

    fn show_shortcut(&self, ui: &mut Ui, shortcut: Shortcut, actions: &mut Vec<Action>) {
        let command = self.command;
        if ui.add(shortcut_button(shortcut)).on_hover_text("Change Shortcut").clicked() {
            actions.push(Action::RecordShortcut { command, replaced: Some(shortcut) });
        }
        let label = format!("Remove {} from {}", shortcut.label(), command.menu_label());
        if icon_button(ui, self.theme, icons::CLOSE, &label).clicked() {
            let all = self.keymap.shortcuts(command).iter().copied();
            actions.push(Action::ChangeShortcuts { command, shortcuts: all.filter(|other| *other != shortcut).collect() });
        }
    }

    fn show_buttons(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let command = self.command;
        let name = command.menu_label();
        let label = format!("Reset {name} to {}", describe_built_in(command));
        ui.add_enabled_ui(self.keymap.is_changed(command), |ui| {
            if icon_button(ui, self.theme, icons::DISCARD, &label).clicked() {
                let shortcuts = command.built_in_shortcuts().to_vec();
                actions.push(Action::ChangeShortcuts { command, shortcuts });
            }
        });
        if icon_button(ui, self.theme, icons::ADD, &format!("Add Shortcut to {name}")).clicked() {
            actions.push(Action::RecordShortcut { command, replaced: None });
        }
    }
}

fn describe_built_in(command: Command) -> String {
    let labels: Vec<String> = command.built_in_shortcuts().iter().map(|shortcut| shortcut.label()).collect();
    if labels.is_empty() { "No Shortcut".to_owned() } else { labels.join(", ") }
}

fn shortcut_button(shortcut: Shortcut) -> Button<'static> {
    Button::new(shortcut.label()).min_size(vec2(SHORTCUT_BUTTON_WIDTH, SHORTCUT_HEIGHT))
}

/// Shows the keys pressed so far, and holds the keyboard so that no other widget reacts to them.
fn show_recorder(ui: &mut Ui, theme: &ColorTheme, recording: &ShortcutRecording) {
    let frame = style::input_frame(theme, true).show(ui, |ui| {
        ui.set_width(SHORTCUT_BUTTON_WIDTH + 14.0);
        match recording.recorded() {
            Some(shortcut) => ui.label(shortcut.label()),
            None => ui.label(RichText::new("Press keys…").color(theme.color("input.placeholderForeground"))),
        };
    });
    let id = Id::unique("shortcut-recorder");
    ui.interact(frame.response.rect, id, Sense::focusable_noninteractive()).request_focus();
    let filter = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
}

fn note(ui: &mut Ui, theme: &ColorTheme, text: &str) {
    ui.label(RichText::new(text).font(fonts::interface(12.0)).color(theme.color("descriptionForeground")));
}

fn warning(ui: &mut Ui, theme: &ColorTheme, text: &str) {
    ui.label(RichText::new(text).font(fonts::interface(12.0)).color(theme.color("list.warningForeground")));
}
