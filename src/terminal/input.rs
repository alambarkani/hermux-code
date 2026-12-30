use alacritty_terminal::term::TermMode;
use eframe::egui::{Key, Modifiers};

/// Translates a key press into the bytes a terminal program expects. Plain text arrives
/// separately, so ordinary letters return `None`.
pub fn encode_key(key: Key, modifiers: Modifiers, mode: TermMode) -> Option<Vec<u8>> {
    if modifiers.ctrl
        && !modifiers.alt
        && let Some(control) = control_character(key)
    {
        return Some(vec![control]);
    }
    if modifiers.alt
        && !modifiers.ctrl
        && let Some(letter) = single_letter(key)
    {
        let letter = if modifiers.shift { letter.to_ascii_uppercase() } else { letter };
        return Some(vec![0x1b, letter]);
    }
    let modifier_code = 1
        + u8::from(modifiers.shift)
        + 2 * u8::from(modifiers.alt)
        + 4 * u8::from(modifiers.ctrl);
    let has_modifiers = modifier_code > 1;

    let cursor_key = |letter: char| {
        if has_modifiers {
            format!("\x1b[1;{modifier_code}{letter}")
        } else if mode.contains(TermMode::APP_CURSOR) {
            format!("\x1bO{letter}")
        } else {
            format!("\x1b[{letter}")
        }
    };
    let function_key = |letter: char| {
        if has_modifiers {
            format!("\x1b[1;{modifier_code}{letter}")
        } else {
            format!("\x1bO{letter}")
        }
    };
    let numbered_key = |number: u8| {
        if has_modifiers {
            format!("\x1b[{number};{modifier_code}~")
        } else {
            format!("\x1b[{number}~")
        }
    };

    let sequence = match key {
        Key::Enter if modifiers.alt => "\x1b\r".to_owned(),
        Key::Enter => "\r".to_owned(),
        Key::Escape => "\x1b".to_owned(),
        Key::Tab if modifiers.shift => "\x1b[Z".to_owned(),
        Key::Tab => "\t".to_owned(),
        Key::Backspace if modifiers.alt => "\x1b\x7f".to_owned(),
        Key::Backspace if modifiers.ctrl => "\x17".to_owned(),
        Key::Backspace => "\x7f".to_owned(),
        Key::ArrowUp => cursor_key('A'),
        Key::ArrowDown => cursor_key('B'),
        Key::ArrowRight => cursor_key('C'),
        Key::ArrowLeft => cursor_key('D'),
        Key::Home => cursor_key('H'),
        Key::End => cursor_key('F'),
        Key::Insert => numbered_key(2),
        Key::Delete => numbered_key(3),
        Key::PageUp => numbered_key(5),
        Key::PageDown => numbered_key(6),
        Key::F1 => function_key('P'),
        Key::F2 => function_key('Q'),
        Key::F3 => function_key('R'),
        Key::F4 => function_key('S'),
        Key::F5 => numbered_key(15),
        Key::F6 => numbered_key(17),
        Key::F7 => numbered_key(18),
        Key::F8 => numbered_key(19),
        Key::F9 => numbered_key(20),
        Key::F10 => numbered_key(21),
        Key::F11 => numbered_key(23),
        Key::F12 => numbered_key(24),
        _ => return None,
    };
    Some(sequence.into_bytes())
}

/// Prepares pasted text, marking it when the program asked to tell pastes from typing.
pub fn encode_paste(text: &str, mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::BRACKETED_PASTE) {
        // Escape characters could end the paste early and run what follows.
        format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

fn single_letter(key: Key) -> Option<u8> {
    let name = key.name().as_bytes();
    (name.len() == 1 && name[0].is_ascii_alphanumeric()).then(|| name[0].to_ascii_lowercase())
}

fn control_character(key: Key) -> Option<u8> {
    match key {
        Key::Space => Some(0),
        Key::OpenBracket => Some(0x1b),
        Key::Backslash => Some(0x1c),
        Key::CloseBracket => Some(0x1d),
        _ => single_letter(key)
            .filter(u8::is_ascii_lowercase)
            .map(|letter| letter - b'a' + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_become_terminal_sequences() {
        let encode = |key, modifiers, mode| {
            encode_key(key, modifiers, mode).map(|bytes| String::from_utf8(bytes).unwrap())
        };
        let none = TermMode::empty();
        let expected = [
            (Key::C, Modifiers::CTRL, none, Some("\x03")),
            (Key::B, Modifiers::ALT, none, Some("\x1bb")),
            (Key::ArrowUp, Modifiers::NONE, none, Some("\x1b[A")),
            (Key::ArrowUp, Modifiers::NONE, TermMode::APP_CURSOR, Some("\x1bOA")),
            (Key::ArrowLeft, Modifiers::CTRL, none, Some("\x1b[1;5D")),
            (Key::Delete, Modifiers::NONE, none, Some("\x1b[3~")),
            (Key::A, Modifiers::NONE, none, None),
        ];
        for (key, modifiers, mode, sequence) in expected {
            assert_eq!(encode(key, modifiers, mode).as_deref(), sequence, "{key:?}");
        }
    }

    #[test]
    fn bracketed_pastes_cannot_be_ended_by_their_content() {
        let pasted = encode_paste("a\x1b[201~b", TermMode::BRACKETED_PASTE);
        assert_eq!(pasted, b"\x1b[200~a[201~b\x1b[201~");
        assert_eq!(encode_paste("a\r\nb", TermMode::empty()), b"a\rb");
    }
}
