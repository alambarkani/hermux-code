use std::fs;
use std::time::Duration;

use eframe::egui::{Key, Modifiers};

use super::driver::Driver;
use super::screenshots::save;
use crate::app::action::Action;
use crate::app::command::Command;
use crate::editor::document::Document;
use crate::editor::text_encoding::TextEncoding;
use crate::language::rename::FileEdits;
use crate::language::text::{TextEdit, TextPosition};
use crate::theme::ThemeKind;

fn driver_with(files: &[(&str, &[u8])]) -> Driver {
    let driver = Driver::new(&[]);
    for (name, bytes) in files {
        fs::write(driver.path(name), bytes).unwrap();
    }
    driver
}

fn bytes(driver: &Driver, name: &str) -> Vec<u8> {
    fs::read(driver.path(name)).unwrap()
}

fn document(driver: &mut Driver) -> &Document {
    let app = driver.app();
    &app.buffers.get(app.active_buffer_id().unwrap()).unwrap().document
}

fn encoding(name: &str) -> TextEncoding {
    TextEncoding::from_name(name).unwrap()
}

/// Clicks through the lists that the status bar opens.
fn pick(driver: &mut Driver, current: &str, purpose: &str, name: &str) {
    driver.click_last(current);
    driver.type_text(purpose);
    driver.press(Modifiers::NONE, Key::Enter);
    driver.type_text(name);
    driver.press(Modifiers::NONE, Key::Enter);
}

fn messages(driver: &mut Driver) -> String {
    driver.app().notifications.texts().join("\n")
}

fn utf16(text: &str) -> Vec<u8> {
    [&[0xFF, 0xFE][..], &TextEncoding::Utf16Le.encode(text).unwrap()].concat()
}

#[test]
fn files_are_edited_in_the_encoding_that_they_have() {
    let mut driver = driver_with(&[("a.txt", &utf16("caf\u{e9}\r\n")), ("b.txt", b"caf\xE9\r\none\n\x80")]);
    driver.open("a.txt");
    assert!(driver.has_label("UTF-16 LE"));
    driver.type_text("\u{416}");
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(bytes(&driver, "a.txt"), utf16("\u{416}caf\u{e9}\r\n"));

    driver.open("b.txt");
    assert!(driver.has_label("Windows-1252"));
    assert_eq!(driver.text(), "caf\u{e9}\none\n\u{20ac}");
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(bytes(&driver, "b.txt"), b"caf\xE9\r\none\n\x80", "an untouched file also keeps mixed line endings");
    driver.type_text("\u{20ac}");
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(bytes(&driver, "b.txt"), b"\x80caf\xE9\r\none\r\n\x80");
}

#[test]
fn a_file_is_reopened_and_converted_from_the_status_bar() {
    let mut driver = driver_with(&[("a.txt", b"\xC1\xC2")]);
    driver.open("a.txt");
    assert_eq!(driver.text(), "\u{c1}\u{c2}");
    pick(&mut driver, "Windows-1252", "reopen", "koi8-r");
    assert_eq!((driver.text().as_str(), document(&mut driver).is_dirty()), ("\u{430}\u{431}", false));
    driver.press(Modifiers::CTRL, Key::Z);
    assert_eq!(driver.text(), "\u{430}\u{431}", "the wrong characters could be saved after undoing");

    fs::write(driver.path("a.txt"), b"\xC2\xC1\xC2").unwrap();
    let id = driver.app().active_buffer_id().unwrap();
    driver.wait_until("the file is reloaded in the same encoding", move |app| {
        app.buffers.get(id).unwrap().document.text() == "\u{431}\u{430}\u{431}"
    });
    driver.restart();
    assert_eq!(driver.text(), "\u{431}\u{430}\u{431}", "the session remembers the choice");

    driver.type_text("x");
    let path = driver.path("a.txt");
    driver.app().perform(Action::OpenWithEncoding { path, encoding: TextEncoding::WESTERN });
    driver.step();
    driver.click("Cancel");
    assert_eq!(driver.text(), "x\u{431}\u{430}\u{431}");
    pick(&mut driver, "KOI8-R", "save", "utf-8 with");
    assert_eq!(bytes(&driver, "a.txt"), "\u{feff}x\u{431}\u{430}\u{431}".as_bytes());
    assert!(driver.has_label("UTF-8 with BOM") && !document(&mut driver).is_dirty());
}

#[test]
fn characters_that_do_not_fit_are_never_replaced() {
    let mut driver = driver_with(&[("a.txt", b"caf\xE9\n")]);
    driver.open("a.txt");
    driver.press(Modifiers::CTRL, Key::End);
    driver.type_text("\u{416}");
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(bytes(&driver, "a.txt"), b"caf\xE9\n");
    driver.click("Save as UTF-8");
    assert_eq!(bytes(&driver, "a.txt"), "caf\u{e9}\n\u{416}".as_bytes());
}

#[test]
fn auto_save_reports_the_same_problem_once() {
    let mut driver = driver_with(&[("a.txt", b"\xE9")]);
    driver.app().settings.auto_save = true;
    driver.open("a.txt");
    let explanation = "line 1 has \"\u{416}\" (U+0416), which Windows-1252 cannot store";
    let mut reports = 0;
    for _ in 0..2 {
        driver.type_text("\u{416}");
        let revision = document(&mut driver).revision();
        driver.wait_until("auto save has tried", move |app| {
            app.buffers.iter().any(|buffer| buffer.unsavable_revision == Some(revision))
        });
        assert!(!driver.has_label("Save as UTF-8"), "auto save does not ask");
        reports += messages(&mut driver).matches(explanation).count();
        driver.app().notifications = Default::default();
    }
    assert_eq!(reports, 1);
}

#[test]
fn files_with_invalid_bytes_only_open_on_purpose_and_are_not_destroyed_silently() {
    let mut driver = driver_with(&[("a.txt", b"\xFF\xFEa\0b")]);
    driver.open("a.txt");
    assert_eq!(driver.tab_titles(), Vec::<String>::new());
    driver.click("Select Encoding\u{2026}");
    driver.type_text("utf-16 le");
    driver.press(Modifiers::NONE, Key::Enter);
    assert_eq!(driver.text(), "a\u{fffd}");
    assert!(messages(&mut driver).contains("not valid UTF-16 LE"));
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(bytes(&driver, "a.txt"), b"\xFF\xFEa\0b", "saving an untouched file changes nothing");

    driver.app().settings.auto_save = true;
    driver.type_text("x");
    std::thread::sleep(Duration::from_millis(1200));
    driver.step();
    assert_eq!(bytes(&driver, "a.txt"), b"\xFF\xFEa\0b");
    driver.app().settings.auto_save = false;
    driver.press(Modifiers::CTRL, Key::S);
    driver.click("Cancel");
    assert_eq!(bytes(&driver, "a.txt"), b"\xFF\xFEa\0b");
    let copy = driver.path("copy.txt");
    driver.press(Modifiers::CTRL, Key::S);
    driver.click("Save Anyway");
    assert_eq!(bytes(&driver, "a.txt"), utf16("xa\u{fffd}"));
    let id = driver.app().active_buffer_id().unwrap();
    assert!(driver.app().save_buffer_to(id, copy));
    assert_eq!(bytes(&driver, "copy.txt"), utf16("xa\u{fffd}"));
}

#[test]
fn edits_and_their_encoding_come_back_after_a_crash() {
    let mut driver = driver_with(&[("a.txt", b"\xC1")]);
    let path = driver.path("a.txt");
    driver.app().perform(Action::OpenWithEncoding { path, encoding: encoding("KOI8-R") });
    driver.step();
    driver.type_text("new ");
    driver.wait_until("the edit is backed up", |app| {
        let folders = fs::read_dir(app.config.backups_folder()).into_iter().flatten().flatten();
        let files = folders.flat_map(|folder| fs::read_dir(folder.path()).into_iter().flatten().flatten());
        files.filter_map(|file| fs::read_to_string(file.path()).ok()).any(|text| text.contains("new \u{430}"))
    });
    driver.crash();
    assert_eq!(driver.text(), "new \u{430}");
    driver.press(Modifiers::CTRL, Key::Z);
    assert_eq!(driver.text(), "\u{430}");
    driver.press(Modifiers::CTRL, Key::Y);
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(bytes(&driver, "a.txt"), b"new \xC1");
}

#[test]
fn replacing_in_files_keeps_encodings_and_names_the_files_it_could_not_change() {
    let mut driver = driver_with(&[
        ("a.txt", b"needle \xE9"),
        ("b.txt", &utf16("needle \u{e9}")),
        ("c.txt", b"\xEF\xBB\xBFneedle \xE9"),
    ]);
    driver.run(Command::ReplaceInFiles);
    driver.type_text("needle");
    driver.wait_until("all files are found", |app| {
        app.search.search.results.len() == 3 && app.search.can_replace()
    });
    driver.app().search.replacement = "\u{e8}".to_owned();
    driver.app().perform(Action::ReplaceInFiles);
    assert_eq!(bytes(&driver, "a.txt"), b"\xE8 \xE9");
    assert_eq!(bytes(&driver, "b.txt"), utf16("\u{e8} \u{e9}"));
    assert!(messages(&mut driver).contains("c.txt: it has bytes that are not valid UTF-8."));
    fs::remove_file(driver.path("c.txt")).unwrap();

    driver.app().search.query.pattern = "\u{e9}".to_owned();
    driver.app().search.replacement = "\u{416}".to_owned();
    driver.wait_until("letters are found in both encodings", |app| {
        app.search.search.results.len() == 2 && app.search.can_replace()
    });
    driver.app().perform(Action::ReplaceInFiles);
    assert_eq!(bytes(&driver, "a.txt"), b"\xE8 \xE9");
    assert_eq!(bytes(&driver, "b.txt"), utf16("\u{e8} \u{416}"));
    assert!(messages(&mut driver).contains("a.txt: line 1 has"));
}

#[test]
fn language_servers_only_change_closed_files_that_they_can_read() {
    let mut driver = driver_with(&[("a.rs", &utf16("fn a() {}")), ("b.rs", b"a();")]);
    let edits = |driver: &Driver, name: &str, column: usize| FileEdits {
        path: driver.path(name),
        edits: vec![TextEdit {
            start: TextPosition { line: 0, column },
            end: TextPosition { line: 0, column: column + 1 },
            text: "b".to_owned(),
        }],
    };
    let files = [edits(&driver, "b.rs", 0), edits(&driver, "a.rs", 3)];
    let refusal = driver.app().apply_workspace_edit(&files).err().unwrap();
    assert_eq!(refusal, "a.rs: it is stored as UTF-16 LE. Open it and try again");
    assert_eq!(bytes(&driver, "b.rs"), b"a();");
    driver.open("a.rs");
    assert!(driver.app().apply_workspace_edit(&files).is_ok());
    assert_eq!((driver.text().as_str(), bytes(&driver, "b.rs").as_slice()), ("fn b() {}", &b"b();"[..]));
}

#[test]
fn only_real_changes_are_marked_in_other_encodings() {
    let mut driver = driver_with(&[("a.txt", b"\xE9\none\n\xE8\n")]);
    driver.git(&["init", "-q", "-b", "main"]);
    driver.git(&["config", "core.autocrlf", "false"]);
    driver.git(&["add", "."]);
    driver.git(&["commit", "-q", "-m", "First"]);
    driver.open("a.txt");
    driver.press(Modifiers::NONE, Key::ArrowDown);
    driver.type_text("x");
    driver.press(Modifiers::CTRL, Key::S);
    driver.run(Command::GitRefresh);
    let has_one_marker = |app: &crate::app::HermuxApp| app.buffers.iter().any(|buffer| buffer.markers().len() == 1);
    driver.wait_until("the changed line is marked", has_one_marker);
    pick(&mut driver, "Windows-1252", "save", "utf-8");
    assert_eq!(bytes(&driver, "a.txt"), "\u{e9}\nxone\n\u{e8}\n".as_bytes());
    driver.run(Command::GitRefresh);
    std::thread::sleep(Duration::from_millis(500));
    driver.step();
    driver.wait_until("the committed version is still understood", has_one_marker);
}

#[test]
#[ignore = "needs a graphics adapter and is judged by eye"]
fn screenshots_of_encodings() {
    let scripts = "\u{65e5}\u{672c}\u{8a9e} \u{304b}\u{306a} \u{d55c}\u{ad6d}\u{c5b4} \u{4e2d}\u{6587} \
        \u{e44}\u{e17}\u{e22}";
    let mut driver = driver_with(&[
        ("menu.txt", b"Caf\xE9 cr\xE8me\n\x80 3,50\n"),
        ("broken.txt", b"\xFF\xFEa\0b"),
        ("asia.txt", scripts.as_bytes()),
    ]);
    for (theme, name) in [(ThemeKind::HermuxDark, "dark"), (ThemeKind::HermuxLight, "light")] {
        driver.app().perform(Action::SetTheme(theme));
        driver.open("menu.txt");
        driver.click_last("Windows-1252");
        save(&mut driver, &format!("encoding-1-choice-{name}"));
        driver.type_text("save");
        driver.press(Modifiers::NONE, Key::Enter);
        save(&mut driver, &format!("encoding-2-list-{name}"));
        driver.press(Modifiers::NONE, Key::Escape);
        driver.type_text("\u{6f22}");
        driver.press(Modifiers::CTRL, Key::S);
        save(&mut driver, &format!("encoding-3-does-not-fit-{name}"));
        driver.click("Cancel");
        driver.press(Modifiers::CTRL, Key::Z);
        driver.open("broken.txt");
        save(&mut driver, &format!("encoding-4-invalid-{name}"));
        driver.click("Cancel");
        let path = driver.path("broken.txt");
        driver.app().perform(Action::OpenWithEncoding { path, encoding: TextEncoding::Utf16Le });
        driver.type_text("x");
        driver.press(Modifiers::CTRL, Key::S);
        save(&mut driver, &format!("encoding-5-losses-{name}"));
        driver.click("Cancel");
        driver.press(Modifiers::CTRL, Key::Z);
        driver.run(Command::CloseEditor);
        driver.app().notifications = Default::default();
        driver.open("asia.txt");
        save(&mut driver, &format!("encoding-7-scripts-{name}"));
        driver.run(Command::OpenSettings);
        save(&mut driver, &format!("encoding-6-settings-{name}"));
    }
}
