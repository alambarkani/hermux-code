use std::fs;

use eframe::egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use super::driver::Driver;
use super::screenshots::save;
use crate::app::action::Action;
use crate::app::command::Command;
use crate::theme::ThemeKind;

fn write_shortcuts(driver: &mut Driver, text: &str) {
    fs::write(driver.app().config.shortcuts_path(), text).unwrap();
}

fn read_shortcuts(driver: &mut Driver) -> Value {
    let text = fs::read_to_string(driver.app().config.shortcuts_path()).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Windows reports a key and the text it types together.
fn press_and_type(driver: &mut Driver, modifiers: Modifiers, key: Key, text: &str) {
    let key_event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
    driver.harness.input_mut().events.extend([key_event(true), Event::Text(text.to_owned()), key_event(false)]);
    driver.step();
}

fn show_command(driver: &mut Driver, filter: &str) {
    driver.press(Modifiers::CTRL, Key::K);
    driver.press(Modifiers::CTRL, Key::S);
    driver.type_text(filter);
}

#[test]
fn shortcuts_are_changed_added_removed_and_reset_on_their_page() {
    let mut driver = Driver::new(&[("a.txt", "x")]);
    driver.open("a.txt");
    show_command(&mut driver, "word wrap");
    assert!(!driver.has_label("Save As…"));

    driver.click("Alt+Z");
    driver.press(Modifiers::CTRL, Key::B);
    assert!(driver.app().is_sidebar_visible, "recorded keys run no command");
    assert!(driver.has_label("Ctrl+B is also used by View: Toggle Side Bar."));
    driver.press(Modifiers::NONE, Key::Escape);
    assert!(driver.has_label("Alt+Z"));

    driver.click("Alt+Z");
    press_and_type(&mut driver, Modifiers::NONE, Key::W, "w");
    assert!(driver.has_label("Start with Ctrl, Alt or a function key, so that you can still type."));
    press_and_type(&mut driver, Modifiers::ALT, Key::W, "w");
    driver.press(Modifiers::NONE, Key::Enter);
    driver.click("Add Shortcut to Toggle Word Wrap");
    driver.press(Modifiers::CTRL, Key::K);
    driver.press(Modifiers::CTRL, Key::W);
    driver.press(Modifiers::NONE, Key::Enter);
    assert_eq!(read_shortcuts(&mut driver), json!({ "toggleWordWrap": ["Alt+W", "Ctrl+K Ctrl+W"] }));

    driver.restart();
    driver.press(Modifiers::ALT, Key::W);
    assert!(driver.app().settings.word_wrap);
    driver.press(Modifiers::ALT, Key::Z);
    assert!(driver.app().settings.word_wrap, "the old shortcut is gone");

    show_command(&mut driver, "word wrap");
    driver.click("Remove Ctrl+K Ctrl+W from Toggle Word Wrap");
    assert_eq!(read_shortcuts(&mut driver), json!({ "toggleWordWrap": ["Alt+W"] }));
    driver.click("Remove Alt+W from Toggle Word Wrap");
    assert_eq!(read_shortcuts(&mut driver), json!({ "toggleWordWrap": [] }));
    driver.click("Reset Toggle Word Wrap to Alt+Z");
    assert_eq!(read_shortcuts(&mut driver), json!({}));
    assert!(driver.has_label("Alt+Z"));
}

#[test]
fn recording_ends_when_something_else_is_clicked() {
    let mut driver = Driver::new(&[]);
    show_command(&mut driver, "save");
    driver.click("Ctrl+S");
    assert!(driver.has_label("Press keys…"));
    driver.click("Ctrl+Shift+S");
    assert!(driver.has_label("Ctrl+S") && !driver.has_label("Ctrl+Shift+S"), "another shortcut is recorded");
    driver.click("Search");
    assert!(driver.app().shortcut_recording.is_none());
    driver.press(Modifiers::CTRL, Key::B);
    assert!(!driver.app().is_sidebar_visible);
}

#[test]
fn clipboard_keys_are_shown_but_fixed() {
    let mut driver = Driver::new(&[]);
    show_command(&mut driver, "paste");
    assert!(driver.has_label("Ctrl+V") && driver.has_label("These keys cannot be changed."));
    assert!(!driver.has_label("Add Shortcut to Paste"));
}

#[test]
fn the_file_can_be_edited_and_keeps_what_it_cannot_say() {
    let mut driver = Driver::new(&[]);
    driver.run(Command::OpenShortcutsFile);
    assert_eq!(driver.text(), "{}");
    driver.press(Modifiers::CTRL, Key::A);
    driver.harness.event(Event::Paste(r#"{ "zoomIn": [], "fly": ["Ctrl+1"], "goToFile": 3, "save": ["Ctrl+Alt+S"] }"#.to_owned()));
    driver.press(Modifiers::CTRL, Key::S);
    let messages = driver.app().notifications.texts().join("\n");
    assert!(messages.contains("skipped: fly, goToFile."), "{messages}");
    assert_eq!(driver.app().keymap.label(Command::ZoomIn), None);
    driver.app().notifications = Default::default();

    // Another program changes the file as well.
    write_shortcuts(&mut driver, r#"{ "fly": ["Ctrl+1"], "undo": ["Ctrl+Alt+U"] }"#);
    driver.app().perform(Action::ChangeShortcuts { command: Command::Find, shortcuts: Vec::new() });
    let expected = json!({ "fly": ["Ctrl+1"], "undo": ["Ctrl+Alt+U"], "find": [] });
    assert_eq!(read_shortcuts(&mut driver), expected);
    assert_eq!(serde_json::from_str::<Value>(&driver.text()).unwrap(), expected, "the open file follows");
}

#[test]
fn a_broken_file_is_reported_and_kept() {
    let mut driver = Driver::new(&[]);
    write_shortcuts(&mut driver, "{ save");
    driver.restart();
    let message = driver.app().notifications.texts().join("\n");
    assert!(message.contains("built-in shortcuts are used"), "{message}");
    assert_eq!(driver.app().keymap.label(Command::Save), Some("Ctrl+S"));
    driver.app().perform(Action::ChangeShortcuts { command: Command::Save, shortcuts: Vec::new() });
    assert_eq!(read_shortcuts(&mut driver), json!({ "save": [] }));
    let broken = driver.app().config.shortcuts_path().with_extension("broken.json");
    assert_eq!(fs::read_to_string(broken).unwrap(), "{ save");
}

#[test]
fn changed_shortcuts_are_shown_everywhere() {
    let mut driver = Driver::new(&[]);
    write_shortcuts(&mut driver, r#"{ "commandPalette": ["Ctrl+Alt+P"], "openSettings": ["Ctrl+P"] }"#);
    driver.restart();
    assert!(driver.has_label("Ctrl+Alt+P"), "the welcome page shows the new shortcut");
    assert!(!driver.has_label("Ctrl+Shift+P"));
    assert_eq!(driver.app().keymap.label(Command::QuickOpen), None, "its shortcut runs another command");
    driver.press(Modifiers::CTRL, Key::P);
    assert!(driver.has_label("Trim Trailing Whitespace"));
}

#[test]
fn keys_of_shortcuts_are_not_typed_and_alt_gr_still_types() {
    let mut driver = Driver::new(&[("a.txt", "")]);
    write_shortcuts(&mut driver, r#"{ "toggleMinimap": ["Ctrl+Alt+Q"] }"#);
    driver.restart();
    driver.open("a.txt");
    press_and_type(&mut driver, Modifiers::ALT, Key::Z, "z");
    assert!(driver.app().settings.word_wrap);
    press_and_type(&mut driver, Modifiers::CTRL | Modifiers::ALT, Key::Q, "@");
    assert!(driver.app().settings.minimap);
    assert_eq!(driver.text(), "@");
    driver.press(Modifiers::CTRL | Modifiers::ALT, Key::Q);
    assert!(!driver.app().settings.minimap);
}

#[test]
fn ctrl_can_be_released_between_the_presses_of_a_shortcut() {
    let mut driver = Driver::new(&[]);
    driver.press(Modifiers::CTRL, Key::K);
    driver.press(Modifiers::CTRL, Key::ControlLeft);
    driver.press(Modifiers::CTRL, Key::T);
    assert!(driver.app().quick_input.is_some(), "the themes are listed");
}

#[test]
#[ignore = "needs a graphics adapter and is judged by eye"]
fn screenshots_of_shortcuts() {
    let mut driver = Driver::new(&[("main.rs", "fn main() {}\n")]);
    write_shortcuts(&mut driver, r#"{ "newFile": ["Ctrl+Alt+N"], "gitPush": ["Ctrl+S"], "openRecent": ["Ctrl+K R"] }"#);
    driver.restart();
    for (theme, name) in [(ThemeKind::HermuxDark, "dark"), (ThemeKind::HermuxLight, "light")] {
        driver.app().perform(Action::SetTheme(theme));
        driver.run(Command::OpenShortcuts);
        save(&mut driver, &format!("20-shortcuts-{name}"));
        driver.harness.get_by_label("Ctrl+O").click();
        driver.step();
        driver.press(Modifiers::CTRL, Key::K);
        save(&mut driver, &format!("21-recording-{name}"));
        driver.press(Modifiers::NONE, Key::Escape);
    }
    driver.click("Add Shortcut to Open Recent…");
    driver.press(Modifiers::NONE, Key::A);
    save(&mut driver, "22-recording-refused");
}
