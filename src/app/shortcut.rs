use eframe::egui::{Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
        label.push_str(key_label(self.key));
        label
    }

    /// Reads what `label` writes, in any case and with the modifiers in any order.
    fn parse(text: &str) -> Option<Self> {
        let (mut ctrl, mut shift, mut alt) = (false, false, false);
        let mut rest = text;
        while let Some((name, after)) = rest.split_once('+') {
            let is_held = match name.to_ascii_lowercase().as_str() {
                "ctrl" => &mut ctrl,
                "shift" => &mut shift,
                "alt" => &mut alt,
                // The key itself can be a plus sign.
                _ => break,
            };
            *is_held = true;
            rest = after;
        }
        let key = key_from_label(rest).filter(|key| !is_modifier(*key))?;
        Some(Self { ctrl, shift, alt, key })
    }

    /// These reach the focused widget as clipboard events, whatever a command would like.
    fn is_reserved_for_clipboard(self) -> bool {
        let Self { ctrl, shift, alt, key } = self;
        match key {
            Key::X | Key::C | Key::V => ctrl && !shift && !alt,
            Key::Insert => ctrl || shift,
            Key::Delete => shift,
            Key::Cut | Key::Copy | Key::Paste => true,
            _ => false,
        }
    }

    /// Whether text could still be typed and edited if this ran a command.
    fn leaves_typing_alone(self) -> bool {
        let is_function_key = (Key::F1..=Key::F35).contains(&self.key);
        self.ctrl || self.alt || is_function_key
    }
}

fn key_label(key: Key) -> &'static str {
    match key {
        Key::Backtick => "`",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Colon => ":",
        Key::Semicolon => ";",
        Key::Quote => "'",
        Key::Slash => "/",
        Key::Backslash => "\\",
        Key::Pipe => "|",
        Key::Questionmark => "?",
        Key::Exclamationmark => "!",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::OpenCurlyBracket => "{",
        Key::CloseCurlyBracket => "}",
        Key::Equals => "=",
        Key::Minus => "-",
        other => other.name(),
    }
}

fn key_from_label(label: &str) -> Option<Key> {
    let is_named = |key: &&Key| key_label(**key).eq_ignore_ascii_case(label) || key.name().eq_ignore_ascii_case(label);
    Key::from_name(label).or_else(|| Key::ALL.iter().find(is_named).copied())
}

/// Ctrl, Shift and Alt are also reported as keys of their own, before the key they are held for.
pub fn is_modifier(key: Key) -> bool {
    (Key::ShiftLeft..=Key::SuperRight).contains(&key)
}

/// One key press, or two in a row such as Ctrl+K Ctrl+O.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

    pub fn parse(text: &str) -> Option<Self> {
        let mut presses = text.split_whitespace();
        let first = KeyPress::parse(presses.next()?)?;
        let second = presses.next().map(|press| KeyPress::parse(press).ok_or(())).transpose().ok()?;
        presses.next().is_none().then_some(Self { first, second })
    }

    /// Why no command can have this shortcut.
    pub fn problem(self) -> Option<&'static str> {
        let is_reserved = |press: KeyPress| press.is_reserved_for_clipboard();
        if is_reserved(self.first) || self.second.is_some_and(is_reserved) {
            Some("These keys always cut, copy or paste.")
        } else if !self.first.leaves_typing_alone() {
            Some("Start with Ctrl, Alt or a function key, so that you can still type.")
        } else {
            None
        }
    }

    /// Whether both cannot work at the same time, because one is the other or its start.
    pub fn collides_with(self, other: Self) -> bool {
        self.first == other.first && (self.second == other.second || self.second.is_none() || other.second.is_none())
    }
}

const fn press(ctrl: bool, shift: bool, alt: bool, key: Key) -> KeyPress {
    KeyPress { ctrl, shift, alt, key }
}

pub const fn single(first: KeyPress) -> Shortcut {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::command::Command;

    #[test]
    fn labels_of_all_shortcuts_can_be_read_again() {
        for shortcut in Command::ALL.iter().flat_map(|command| command.built_in_shortcuts()) {
            assert_eq!(Shortcut::parse(&shortcut.label()), Some(*shortcut), "{}", shortcut.label());
        }
        for key in Key::ALL.iter().filter(|key| !is_modifier(**key)) {
            assert_eq!(Shortcut::parse(&ctrl(*key).label()), Some(ctrl(*key)));
        }
    }

    #[test]
    fn case_and_the_order_of_modifiers_do_not_matter() {
        assert_eq!(Shortcut::parse("alt+CTRL+up"), Some(ctrl_alt(Key::ArrowUp)));
        assert_eq!(Shortcut::parse(" ctrl+k  s "), Some(after_ctrl_k(plain(Key::S))));
        assert_eq!(Shortcut::parse("Ctrl++"), Some(ctrl(Key::Plus)));
        for text in ["", "Ctrl", "Ctrl+", "Hyper+S", "Ctrl+Foo", "Ctrl+K Ctrl+", "Ctrl+K S S", "Ctrl+ShiftLeft"] {
            assert_eq!(Shortcut::parse(text), None, "{text}");
        }
    }

    #[test]
    fn shortcuts_leave_typing_and_the_clipboard_alone() {
        let is_refused = |text| Shortcut::parse(text).unwrap().problem().is_some();
        for text in ["A", "Shift+A", "1", ";", "Space", "Enter", "Shift+Tab", "Backspace", "Up", "Escape", "S Ctrl+K",
            "Ctrl+X", "Ctrl+K Ctrl+C", "Shift+Insert"]
        {
            assert!(is_refused(text), "{text}");
        }
        for text in ["F5", "Shift+F5", "Alt+A", "Ctrl+Enter", "Ctrl+K S", "Ctrl+Shift+V"] {
            assert!(!is_refused(text), "{text}");
        }
    }
}
