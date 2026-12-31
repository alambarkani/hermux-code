use eframe::egui::{Event, Key};

use super::command::Command;
use super::shortcut::{KeyPress, Shortcut, is_modifier, single};

/// Keys that the user presses to give a command a shortcut.
pub struct ShortcutRecording {
    command: Command,
    /// The shortcut that is changed, or nothing when another one is added.
    replaced: Option<Shortcut>,
    recorded: Option<Shortcut>,
    problem: Option<&'static str>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RecordingResult {
    Unfinished,
    Cancelled,
    Finished(Shortcut),
}

impl ShortcutRecording {
    pub fn new(command: Command, replaced: Option<Shortcut>) -> Self {
        Self { command, replaced, recorded: None, problem: None }
    }

    pub fn command(&self) -> Command {
        self.command
    }

    pub fn replaced(&self) -> Option<Shortcut> {
        self.replaced
    }

    pub fn recorded(&self) -> Option<Shortcut> {
        self.recorded
    }

    /// Why the last key press was not taken.
    pub fn problem(&self) -> Option<&'static str> {
        self.problem
    }

    pub fn handle(&mut self, event: &Event) -> RecordingResult {
        match event {
            // These keys never arrive as key presses.
            Event::Cut | Event::Copy | Event::Paste(_) | Event::PasteImage(_) => {
                self.record(KeyPress { ctrl: true, shift: false, alt: false, key: Key::X });
            }
            Event::Key { key, pressed: true, repeat: false, modifiers, .. } if !is_modifier(*key) => {
                match (key, modifiers.any(), self.recorded) {
                    (Key::Escape, false, _) => return RecordingResult::Cancelled,
                    (Key::Enter, false, Some(shortcut)) => return RecordingResult::Finished(shortcut),
                    (Key::Enter, false, None) => {}
                    _ => self.record(KeyPress::new(*modifiers, *key)),
                }
            }
            _ => {}
        }
        RecordingResult::Unfinished
    }

    /// Adds a second key press to the first one, and starts again after that.
    fn record(&mut self, press: KeyPress) {
        let shortcut = match self.recorded {
            Some(Shortcut { first, second: None }) => Shortcut { first, second: Some(press) },
            _ => single(press),
        };
        self.problem = shortcut.problem();
        if self.problem.is_none() {
            self.recorded = Some(shortcut);
        }
    }

    /// The shortcuts of the command with the new one in place.
    pub fn apply(&self, shortcuts: &[Shortcut], recorded: Shortcut) -> Vec<Shortcut> {
        let mut changed: Vec<Shortcut> = shortcuts.iter().copied().filter(|shortcut| *shortcut != recorded).collect();
        match changed.iter().position(|shortcut| Some(*shortcut) == self.replaced) {
            Some(index) => changed[index] = recorded,
            None if self.replaced == Some(recorded) => return shortcuts.to_vec(),
            None => changed.push(recorded),
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    use crate::app::shortcut::{after_ctrl_k, alt, ctrl};

    fn press(recording: &mut ShortcutRecording, modifiers: Modifiers, key: Key) -> RecordingResult {
        recording.handle(&Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers })
    }

    #[test]
    fn one_or_two_presses_are_recorded_until_enter() {
        let mut recording = ShortcutRecording::new(Command::Save, None);
        press(&mut recording, Modifiers::NONE, Key::Enter);
        press(&mut recording, Modifiers::CTRL, Key::ControlLeft);
        press(&mut recording, Modifiers::NONE, Key::S);
        assert!(recording.recorded().is_none() && recording.problem().is_some());
        press(&mut recording, Modifiers::CTRL, Key::K);
        assert_eq!((recording.recorded(), recording.problem()), (Some(ctrl(Key::K)), None));
        recording.handle(&Event::Copy);
        assert!(recording.recorded() == Some(ctrl(Key::K)) && recording.problem().is_some());
        press(&mut recording, Modifiers::CTRL, Key::Enter);
        assert_eq!(recording.recorded(), Some(after_ctrl_k(ctrl(Key::Enter))));
        press(&mut recording, Modifiers::ALT, Key::S);
        assert_eq!(press(&mut recording, Modifiers::NONE, Key::Enter), RecordingResult::Finished(alt(Key::S)));
        assert_eq!(press(&mut recording, Modifiers::NONE, Key::Escape), RecordingResult::Cancelled);
    }

    #[test]
    fn a_recorded_shortcut_replaces_or_joins_the_others() {
        let shortcuts = [ctrl(Key::S), alt(Key::S)];
        let change = ShortcutRecording::new(Command::Save, Some(ctrl(Key::S)));
        assert_eq!(change.apply(&shortcuts, ctrl(Key::Q)), [ctrl(Key::Q), alt(Key::S)]);
        assert_eq!(change.apply(&shortcuts, alt(Key::S)), [alt(Key::S)]);
        assert_eq!(change.apply(&shortcuts, ctrl(Key::S)), shortcuts);
        let add = ShortcutRecording::new(Command::Save, None);
        assert_eq!(add.apply(&shortcuts, ctrl(Key::Q)), [ctrl(Key::S), alt(Key::S), ctrl(Key::Q)]);
    }
}
