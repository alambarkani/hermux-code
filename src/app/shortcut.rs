use eframe::egui::{Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl KeyPress {
    pub fn new(modifiers: Modifiers, key: Key) -> Self {
        Self {
            ctrl: modifiers.ctrl || modifiers.command,
            shift: modifiers.shift,
            alt: modifiers.alt,
            key,
        }
    }

    pub fn label(self) -> String {
        let mut label = String::new();
        for (is_held, name) in [(self.ctrl, "Ctrl+"), (self.shift, "Shift+"), (self.alt, "Alt+")] {
            if is_held {
                label.push_str(name);
            }
        }
        label.push_str(match self.key {
            Key::ArrowUp => "Up",
            Key::ArrowDown => "Down",
            Key::ArrowLeft => "Left",
            Key::ArrowRight => "Right",
            Key::PageUp => "PageUp",
            Key::PageDown => "PageDown",
            Key::Backtick => "`",
            Key::Comma => ",",
            Key::Slash => "/",
            Key::Backslash => "\\",
            Key::OpenBracket => "[",
            Key::CloseBracket => "]",
            Key::Equals => "=",
            Key::Minus => "-",
            other => other.name(),
        });
        label
    }
}

/// One key press, or two in a row such as Ctrl+K Ctrl+O.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub first: KeyPress,
    pub second: Option<KeyPress>,
}

impl Shortcut {
    pub fn label(self) -> String {
        match self.second {
            Some(second) => format!("{} {}", self.first.label(), second.label()),
            None => self.first.label(),
        }
    }
}

const fn press(ctrl: bool, shift: bool, alt: bool, key: Key) -> KeyPress {
    KeyPress { ctrl, shift, alt, key }
}

const fn single(first: KeyPress) -> Shortcut {
    Shortcut { first, second: None }
}

pub const fn plain(key: Key) -> Shortcut {
    single(press(false, false, false, key))
}

pub const fn shift(key: Key) -> Shortcut {
    single(press(false, true, false, key))
}

pub const fn alt(key: Key) -> Shortcut {
    single(press(false, false, true, key))
}

pub const fn shift_alt(key: Key) -> Shortcut {
    single(press(false, true, true, key))
}

pub const fn ctrl(key: Key) -> Shortcut {
    single(press(true, false, false, key))
}

pub const fn ctrl_shift(key: Key) -> Shortcut {
    single(press(true, true, false, key))
}

pub const fn ctrl_alt(key: Key) -> Shortcut {
    single(press(true, false, true, key))
}

pub const fn after_ctrl_k(second: Shortcut) -> Shortcut {
    Shortcut {
        first: press(true, false, false, Key::K),
        second: Some(second.first),
    }
}
