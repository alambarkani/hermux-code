use eframe::egui::{Event, Popup};

use super::HermuxApp;
use super::command::{Command, Scope};
use super::keymap::{KeyLookup, Keymap};
use super::shortcut::{KeyPress, Shortcut, is_modifier};
use super::shortcut_recording::RecordingResult;
use crate::editor::text_file::modified_time;
use crate::settings::ShortcutEntries;
use crate::ui::editor::editor_id;
use crate::ui::panels::terminal::TerminalPanel;

impl HermuxApp {
    /// Runs commands for pressed shortcuts and hides those keys from the widgets.
    pub(super) fn handle_shortcuts(&mut self) {
        if self.dialog.is_some() || Popup::is_any_open(&self.context) {
            return;
        }
        let focused = self.context.memory(|memory| memory.focused());
        let is_terminal_focused = focused == Some(TerminalPanel::focus_id());
        let is_editor_focused = focused == Some(editor_id(self.groups.active_index()));
        let is_active = |scope| match scope {
            Scope::Always => true,
            Scope::Window => !is_terminal_focused,
            Scope::Editor => is_editor_focused,
        };
        let mut commands = Vec::new();
        let mut remaining = Vec::new();
        let mut events = self.context.input_mut(|input| std::mem::take(&mut input.events)).into_iter().peekable();
        while let Some(event) = events.next() {
            let types_text = matches!(events.peek(), Some(Event::Text(_)));
            let Some(press) = shortcut_press(&event, types_text) else {
                remaining.push(event);
                continue;
            };
            let pending = self.pending_key.take();
            match self.keymap.find_command(pending, press, is_active) {
                KeyLookup::Run(command) => commands.push(command),
                KeyLookup::WaitForSecond => self.pending_key = Some(press),
                KeyLookup::None if pending.is_some() => {}
                KeyLookup::None => {
                    remaining.push(event);
                    continue;
                }
            }
            // The key of a shortcut such as Ctrl+K S or Alt+Z must not be typed as well.
            if types_text {
                events.next();
            }
        }
        self.context.input_mut(|input| input.events = remaining);
        for command in commands {
            self.quick_input = None;
            self.symbol_rename = None;
            self.run(command);
        }
    }

    /// Gives all keys to the shortcut that is being recorded, so that they do nothing else.
    pub(super) fn record_shortcut(&mut self) {
        let Some(mut recording) = self.shortcut_recording.take() else {
            return;
        };
        let has_clicked = self.context.input(|input| input.pointer.any_released());
        if has_clicked || self.dialog.is_some() || self.quick_input.is_some() || !self.groups.shows_shortcuts() {
            return;
        }
        let events = self.context.input_mut(|input| std::mem::take(&mut input.events));
        let (keys, remaining): (Vec<Event>, Vec<Event>) = events.into_iter().partition(is_from_keyboard);
        self.context.input_mut(|input| input.events = remaining);
        for event in &keys {
            match recording.handle(event) {
                RecordingResult::Unfinished => {}
                RecordingResult::Cancelled => return,
                RecordingResult::Finished(shortcut) => {
                    let command = recording.command();
                    let shortcuts = recording.apply(self.keymap.shortcuts(command), shortcut);
                    self.change_shortcuts(command, &shortcuts);
                    return;
                }
            }
        }
        self.shortcut_recording = Some(recording);
    }

    pub(super) fn change_shortcuts(&mut self, command: Command, shortcuts: &[Shortcut]) {
        // Nobody watches the configuration folder, so another program may have changed the file.
        self.reload_shortcuts();
        let entries = match self.keymap.entries_with(command, shortcuts) {
            Ok(entries) => entries,
            Err(problem) => {
                self.notifications.error(problem);
                return;
            }
        };
        self.save_shortcuts(&entries);
        self.keymap = Keymap::new(entries);
        self.check_open_files();
    }

    fn save_shortcuts(&mut self, entries: &ShortcutEntries) {
        if let Err(error) = self.config.save_shortcuts(entries) {
            self.notifications.error(format!("Shortcuts could not be saved: {error}"));
        }
        self.shortcuts_modified = modified_time(&self.config.shortcuts_path());
    }

    /// Takes in the file if it has changed since it was read or written.
    pub(super) fn reload_shortcuts(&mut self) {
        let modified = modified_time(&self.config.shortcuts_path());
        if modified == self.shortcuts_modified {
            return;
        }
        self.shortcuts_modified = modified;
        let (entries, error) = self.config.load_shortcuts();
        self.keymap = Keymap::new(entries);
        for problem in [error, self.keymap.describe_skipped()].into_iter().flatten() {
            self.notifications.error(problem);
        }
    }

    pub(super) fn open_shortcuts_file(&mut self) {
        let path = self.config.shortcuts_path();
        if !path.exists() {
            self.save_shortcuts(&ShortcutEntries::default());
        }
        self.open_file(&path, None, false);
    }
}

/// The key press of an event that may belong to a shortcut.
fn shortcut_press(event: &Event, types_text: bool) -> Option<KeyPress> {
    let Event::Key { key, pressed: true, modifiers, .. } = event else {
        return None;
    };
    let press = KeyPress::new(*modifiers, *key);
    // Many keyboards type signs such as @ with AltGr, which can arrive as Ctrl and Alt.
    let is_alt_gr = press.ctrl && press.alt && types_text;
    (!is_modifier(*key) && !is_alt_gr).then_some(press)
}

fn is_from_keyboard(event: &Event) -> bool {
    matches!(
        event,
        Event::Key { .. }
            | Event::Text(_)
            | Event::Ime(_)
            | Event::Cut
            | Event::Copy
            | Event::Paste(_)
            | Event::PasteImage(_)
    )
}
