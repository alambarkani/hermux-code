use std::fs;
use std::time::{Duration, SystemTime};

use eframe::egui::{Key, Modifiers};

use super::driver::Driver;
use crate::app::command::Command;

#[test]
fn files_open_from_the_explorer_and_previews_share_a_tab() {
    let mut driver = Driver::new(&[("a.txt", "a"), ("b.txt", "b"), ("src/c.txt", "c")]);
    driver.click("a.txt");
    assert_eq!(driver.tab_titles(), ["a.txt"]);
    driver.click("b.txt");
    assert_eq!(driver.tab_titles(), ["b.txt"]);
    driver.click("src");
    assert!(driver.has_label("c.txt"));
}

#[test]
fn new_files_are_named_in_the_explorer() {
    let mut driver = Driver::new(&[("a.txt", "")]);
    driver.click("New File…");
    driver.type_text("notes.md");
    driver.press(Modifiers::NONE, Key::Enter);
    assert!(driver.path("notes.md").is_file());
    assert_eq!(driver.tab_titles(), ["notes.md"]);
}

#[test]
fn closing_an_edited_file_asks_first() {
    let mut driver = Driver::new(&[("a.txt", "old")]);
    driver.open("a.txt");
    driver.type_text("new ");
    driver.press(Modifiers::CTRL, Key::W);
    driver.click("Cancel");
    assert_eq!(driver.tab_titles(), ["a.txt"]);
    driver.press(Modifiers::CTRL, Key::W);
    driver.click("Save");
    assert_eq!(driver.tab_titles(), Vec::<String>::new());
    assert_eq!(driver.read("a.txt"), "new old");
}

#[test]
fn saving_never_overwrites_changes_of_other_programs_silently() {
    let mut driver = Driver::new(&[("a.txt", "old")]);
    driver.open("a.txt");
    driver.type_text("mine ");
    fs::write(driver.path("a.txt"), "theirs").unwrap();
    let later = SystemTime::now() + Duration::from_secs(5);
    let file = fs::File::options().write(true).open(driver.path("a.txt")).unwrap();
    file.set_modified(later).unwrap();
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(driver.read("a.txt"), "theirs");
    driver.click("Overwrite");
    assert_eq!(driver.read("a.txt"), "mine old");
}

#[test]
fn auto_save_writes_after_a_pause_but_never_over_other_changes() {
    let mut driver = Driver::new(&[("a.txt", "old")]);
    driver.app().settings.auto_save = true;
    driver.open("a.txt");
    driver.type_text("new ");
    let path = driver.path("a.txt");
    driver.wait_until("the file is saved", move |_| fs::read_to_string(&path).unwrap() == "new old");

    driver.type_text("more ");
    let path = driver.path("a.txt");
    fs::write(&path, "theirs").unwrap();
    driver.wait_until("the conflict is noticed", |app| {
        app.buffers.iter().any(|buffer| buffer.has_disk_conflict)
    });
    std::thread::sleep(Duration::from_millis(1200));
    driver.step();
    assert_eq!(driver.read("a.txt"), "theirs");
}

#[test]
fn unedited_files_follow_changes_on_disk() {
    let mut driver = Driver::new(&[("a.txt", "old")]);
    driver.open("a.txt");
    fs::write(driver.path("a.txt"), "changed elsewhere").unwrap();
    let id = driver.app().active_buffer_id().unwrap();
    driver.wait_until("the file is reloaded", move |app| {
        app.buffers.get(id).unwrap().document.text() == "changed elsewhere"
    });
}

#[test]
fn a_renamed_file_keeps_its_tab() {
    let mut driver = Driver::new(&[("src/a.txt", "text")]);
    driver.open("src/a.txt");
    let folder = driver.path("src");
    driver.app().rename_item(&folder, "lib");
    driver.type_text("more ");
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(driver.read("lib/a.txt"), "more text");
}

#[test]
fn the_session_comes_back_after_a_restart() {
    let mut driver = Driver::new(&[("a.txt", "1\n2\n3"), ("b.txt", "b")]);
    driver.open("a.txt");
    driver.press(Modifiers::CTRL, Key::End);
    driver.open("b.txt");
    driver.run(Command::ToggleSidebar);
    driver.restart();
    assert_eq!(driver.tab_titles(), ["a.txt", "b.txt"]);
    assert_eq!(driver.text(), "b");
    let app = driver.app();
    assert!(!app.is_sidebar_visible);
    let first = app.buffers.iter().next().unwrap();
    assert_eq!(first.document.line_of(first.document.primary().head), 2);
}

#[test]
fn unreadable_files_show_a_message() {
    let mut driver = Driver::new(&[("a.bin", "\0\0")]);
    driver.open("a.bin");
    assert_eq!(driver.tab_titles(), Vec::<String>::new());
    let messages = driver.app().notifications.texts().join("\n");
    assert!(messages.contains("binary"), "{messages}");
}

#[test]
fn a_folder_without_open_files_comes_back_too() {
    let mut driver = Driver::new(&[("a.txt", "")]);
    driver.restart();
    assert!(driver.has_label("a.txt"));
}
