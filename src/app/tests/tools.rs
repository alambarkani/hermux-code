use eframe::egui::{Key, Modifiers};

use super::driver::Driver;
use crate::app::command::Command;
use crate::theme::ThemeKind;

#[test]
fn quick_open_finds_files_and_commands() {
    let mut driver = Driver::new(&[("src/main.rs", "fn main() {}"), ("readme.md", "")]);
    driver.wait_until("files are indexed", |app| {
        !app.folder.as_ref().unwrap().index.files().is_empty()
    });
    driver.press(Modifiers::CTRL, Key::P);
    driver.type_text("main");
    driver.press(Modifiers::NONE, Key::Enter);
    assert_eq!(driver.tab_titles(), ["main.rs"]);

    driver.press(Modifiers::CTRL | Modifiers::SHIFT, Key::P);
    driver.type_text("toggle minimap");
    driver.press(Modifiers::NONE, Key::Enter);
    assert!(!driver.app().settings.minimap);
}

#[test]
fn lines_are_reached_by_number_and_with_back() {
    let mut driver = Driver::new(&[("a.txt", &"line\n".repeat(100))]);
    driver.open("a.txt");
    driver.press(Modifiers::CTRL, Key::G);
    driver.type_text("50");
    driver.press(Modifiers::NONE, Key::Enter);
    let line = |driver: &mut Driver| {
        let app = driver.app();
        let document = &app.buffers.get(app.active_buffer_id().unwrap()).unwrap().document;
        document.line_of(document.primary().head) + 1
    };
    assert_eq!(line(&mut driver), 50);
    driver.press(Modifiers::ALT, Key::ArrowLeft);
    assert_eq!(line(&mut driver), 1);
}

#[test]
fn search_lists_matches_and_replaces_them_in_all_files() {
    let mut driver = Driver::new(&[("a.txt", "needle\n"), ("b/c.txt", "a needle\n")]);
    driver.run(Command::ReplaceInFiles);
    driver.type_text("needle");
    driver.wait_until("both files are found", |app| app.search.search.results.len() == 2);
    driver.wait_until("the search is done", |app| !app.search.search.is_running);
    driver.app().search.replacement = "thread".to_owned();
    driver.step();
    driver.click("Replace All");
    driver.click("Replace");
    assert_eq!(driver.read("a.txt"), "thread\n");
    assert_eq!(driver.read("b/c.txt"), "a thread\n");
}

#[test]
fn settings_change_the_theme_and_are_remembered() {
    let mut driver = Driver::new(&[]);
    driver.run(Command::SelectTheme);
    driver.type_text("light");
    driver.press(Modifiers::NONE, Key::Enter);
    assert_eq!(driver.app().theme.kind, ThemeKind::HermuxLight);
    driver.restart();
    assert_eq!(driver.app().theme.kind, ThemeKind::HermuxLight);
    driver.run(Command::OpenSettings);
    assert!(driver.has_label("Trim Trailing Whitespace"));
}

#[test]
fn a_terminal_opens_and_closes_with_the_panel() {
    let mut driver = Driver::new(&[]);
    driver.app().settings.terminal_shell = if cfg!(windows) { "cmd.exe" } else { "sh" }.to_owned();
    driver.press(Modifiers::CTRL, Key::Backtick);
    assert!(driver.app().is_panel_visible);
    driver.type_text("exit");
    driver.press(Modifiers::NONE, Key::Enter);
    driver.wait_until("the shell has ended", |app| app.terminals.is_empty());
    assert!(!driver.app().is_panel_visible);
}

#[test]
fn the_notices_name_everything_inside_of_the_program() {
    let mut driver = Driver::new(&[]);
    for _ in 0..2 {
        driver.run(Command::ShowThirdPartyNotices);
        assert_eq!(driver.tab_titles(), ["THIRD-PARTY-NOTICES.txt"]);
    }
    let notices = driver.text();
    assert!(["JetBrains Mono", "Codicons", "Seti UI", "\negui "].iter().all(|name| notices.contains(name)));
}
