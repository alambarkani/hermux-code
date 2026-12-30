use eframe::egui::{Event, Key, Modifiers};

use super::driver::Driver;
use crate::app::command::Command;

#[test]
fn typing_saving_and_undoing_work_through_the_keyboard() {
    let mut driver = Driver::new(&[("a.rs", "fn main() {}\n")]);
    driver.open("a.rs");
    driver.press(Modifiers::CTRL, Key::End);
    driver.type_text("// hi");
    driver.press(Modifiers::NONE, Key::Enter);
    assert_eq!(driver.text(), "fn main() {}\n// hi\n");
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(driver.read("a.rs").replace("\r\n", "\n"), "fn main() {}\n// hi\n");
    driver.press(Modifiers::CTRL, Key::Z);
    driver.press(Modifiers::CTRL, Key::Z);
    assert_eq!(driver.text(), "fn main() {}\n");
}

#[test]
fn clipboard_events_reach_the_editor() {
    let mut driver = Driver::new(&[("a.txt", "one two")]);
    driver.open("a.txt");
    driver.press(Modifiers::CTRL, Key::A);
    driver.harness.event(Event::Paste("three".to_owned()));
    driver.step();
    assert_eq!(driver.text(), "three");
}

#[test]
fn clicking_places_the_cursor_and_double_clicking_selects_a_word() {
    let mut driver = Driver::new(&[("a.txt", "alpha beta gamma\n")]);
    driver.open("a.txt");
    let id = crate::ui::editor::editor_id(0);
    let rect = driver.harness.ctx.read_response(id).unwrap().rect;
    // The text starts after the gutter; this point is inside of "alpha" on the first line.
    let point = rect.min + eframe::egui::vec2(85.0, 10.0);
    for _ in 0..2 {
        driver.harness.drag_at(point);
        driver.harness.step();
        driver.harness.drop_at(point);
        driver.harness.step();
    }
    let app = driver.app();
    let buffer = app.buffers.get(app.active_buffer_id().unwrap()).unwrap();
    assert_eq!(buffer.document.slice(buffer.document.primary().range()), "alpha");
}

#[test]
fn find_selects_matches_and_replace_all_changes_them() {
    let mut driver = Driver::new(&[("a.txt", "cat dog cat\n")]);
    driver.open("a.txt");
    driver.press(Modifiers::CTRL, Key::H);
    driver.type_text("cat");
    assert!(driver.has_label("1 of 2"), "{:?}", driver.harness.root());
    driver.app().groups.active_tab_mut().unwrap().view.find.replacement = "fox".to_owned();
    driver.click("Replace All");
    assert_eq!(driver.text(), "fox dog fox\n");
    driver.press(Modifiers::NONE, Key::Escape);
    assert!(!driver.has_label("Replace All"));
}

#[test]
fn two_part_shortcuts_do_not_type_their_letters() {
    let mut driver = Driver::new(&[("a.txt", "x")]);
    driver.open("a.txt");
    driver.type_text("y");
    driver.press(Modifiers::CTRL, Key::K);
    // Windows reports a key and the text it types together.
    driver.harness.input_mut().events.extend([
        Event::Key { key: Key::S, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE },
        Event::Text("s".to_owned()),
    ]);
    driver.step();
    assert_eq!(driver.text(), "yx");
    assert_eq!(driver.read("a.txt"), "yx");
}

#[test]
fn split_editors_show_the_same_document() {
    let mut driver = Driver::new(&[("a.txt", "x")]);
    driver.open("a.txt");
    driver.run(Command::SplitEditor);
    driver.type_text("y");
    assert_eq!(driver.tab_titles(), ["a.txt", "a.txt"]);
    driver.press(Modifiers::CTRL, Key::Num1);
    driver.type_text("z");
    assert_eq!(driver.text(), "yzx");
}

#[test]
fn a_large_file_opens_and_scrolls_to_its_end() {
    let text = "let value = compute(1, \"two\"); // comment\n".repeat(50_000);
    let mut driver = Driver::new(&[("big.rs", &text)]);
    driver.open("big.rs");
    driver.press(Modifiers::CTRL, Key::End);
    driver.type_text("end");
    assert!(driver.text().ends_with("comment\nend"));
}
