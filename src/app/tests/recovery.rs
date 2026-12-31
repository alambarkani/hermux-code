use std::fs;

use eframe::App;
use eframe::egui::{Key, Modifiers};

use super::driver::Driver;
use crate::app::HermuxApp;
use crate::app::command::Command;

fn backups(app: &HermuxApp) -> Vec<String> {
    let folders = fs::read_dir(app.config.backups_folder()).into_iter().flatten().flatten();
    folders
        .flat_map(|folder| fs::read_dir(folder.path()).into_iter().flatten().flatten())
        .filter(|file| file.path().extension().is_some_and(|extension| extension == "json"))
        .filter_map(|file| fs::read_to_string(file.path()).ok())
        .collect()
}

fn edit_and_crash(driver: &mut Driver) {
    driver.open("a.txt");
    driver.type_text("new ");
    driver.run(Command::NewFile);
    driver.type_text("note");
    driver.wait_until("the edits are backed up", |app| {
        let backups = backups(app).concat();
        backups.contains("\"new old\"") && backups.contains("\"note\"")
    });
    driver.crash();
}

#[test]
fn unsaved_edits_come_back_after_a_crash() {
    let mut driver = Driver::new(&[("a.txt", "old")]);
    edit_and_crash(&mut driver);
    assert_eq!(driver.tab_titles(), ["a.txt", "Untitled-1"]);
    assert_eq!(driver.text(), "note");
    assert_eq!(driver.read("a.txt"), "old");
    assert!(driver.app().notifications.texts()[0].contains("a.txt, Untitled-1"));
    driver.open("a.txt");
    assert_eq!(driver.text(), "new old");
    driver.type_text("er");
    assert_eq!(driver.text(), "new erold");
    driver.press(Modifiers::CTRL, Key::Z);
    driver.press(Modifiers::CTRL, Key::Z);
    assert_eq!(driver.text(), "old");
    assert_eq!(driver.app().buffers.unsaved().len(), 1);
    driver.press(Modifiers::CTRL, Key::Y);
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(driver.read("a.txt"), "new old");
}

#[test]
fn restored_edits_never_overwrite_newer_files_silently() {
    let mut driver = Driver::new(&[("a.txt", "old")]);
    let path = driver.path("a.txt");
    edit_and_crash(&mut driver);
    let newer = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    fs::write(&path, "theirs").unwrap();
    fs::File::options().write(true).open(&path).unwrap().set_modified(newer).unwrap();
    driver.crash();
    driver.open("a.txt");
    assert_eq!(driver.text(), "new old");
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(driver.read("a.txt"), "theirs");
    assert!(driver.has_label("Overwrite"));
}

#[test]
fn edits_of_deleted_files_come_back() {
    let mut driver = Driver::new(&[("a.txt", "old")]);
    edit_and_crash(&mut driver);
    fs::remove_file(driver.path("a.txt")).unwrap();
    driver.crash();
    assert_eq!(driver.tab_titles(), ["a.txt", "Untitled-1"]);
    driver.open("a.txt");
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(driver.read("a.txt"), "new old");
}

#[test]
fn closing_properly_leaves_nothing_behind() {
    let mut driver = Driver::new(&[("a.txt", "old")]);
    edit_and_crash(&mut driver);
    driver.app().on_exit(None);
    assert_eq!(backups(driver.app()).len(), 2, "Windows can end the program without asking");

    driver.app().may_close = true;
    driver.app().on_exit(None);
    assert_eq!(backups(driver.app()).len(), 0);
}
