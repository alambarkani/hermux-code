use std::fs;

use eframe::egui::Color32;

use super::driver::Driver;
use crate::app::HermuxApp;
use crate::app::command::Command;
use crate::app::language_reports::{LanguageReports, ReportReceivers};
use crate::language::activity::ServerActivity;
use crate::language::tokens::{DocumentTokens, Token, TokenKind};

fn listening(files: &[(&str, &str)]) -> (Driver, ReportReceivers) {
    let mut driver = Driver::new(files);
    let (receivers, reports) = LanguageReports::new(&driver.app().context.clone());
    driver.app().language_reports = Some(reports);
    (driver, receivers)
}

fn first_color(app: &HermuxApp, line: usize) -> Color32 {
    app.buffers.iter().next().unwrap().spans(line)[0].color
}

#[test]
fn a_file_opens_again_with_the_colors_that_it_had() {
    let (mut driver, receivers) = listening(&[("a.rs", "one();\ntwo();\n")]);
    driver.open("a.rs");
    let plain = first_color(driver.app(), 0);
    let buffer = driver.app().buffers.iter().next().unwrap();
    let (path, text) = (buffer.document.path().unwrap().to_path_buf(), buffer.document.rope().clone());
    let token = || vec![Token { range: 0..3, kind: TokenKind::Macro }];
    (receivers.tokens)(DocumentTokens { path: path.clone(), text, lines: vec![token(), token(), vec![]] });
    driver.step();
    let exact = first_color(driver.app(), 0);
    assert_ne!(exact, plain);

    driver.run(Command::CloseEditor);
    assert_eq!(driver.app().buffers.iter().count(), 0);
    driver.open("a.rs");
    assert_eq!((first_color(driver.app(), 0), first_color(driver.app(), 1)), (exact, exact));

    driver.run(Command::CloseEditor);
    fs::write(&path, "new();\ntwo();\n").unwrap();
    driver.open("a.rs");
    assert_eq!((first_color(driver.app(), 0), first_color(driver.app(), 1)), (plain, exact));

    driver.run(Command::CloseEditor);
    driver.app().start_language_servers();
    driver.open("a.rs");
    assert_eq!(first_color(driver.app(), 1), plain);
}

#[test]
fn the_status_bar_shows_what_a_language_server_is_busy_with() {
    let (mut driver, receivers) = listening(&[]);
    let mut report = |server: usize, activity: Option<&str>| {
        (receivers.activities)(ServerActivity { server, activity: activity.map(str::to_owned) });
        driver.step();
        ["Rust: Indexing 45%", "Go: Loading…"].map(|label| driver.has_label(label))
    };
    assert_eq!(report(1, Some("Go: Loading…")), [false, true]);
    assert_eq!(report(0, Some("Rust: Indexing 45%")), [true, false]);
    assert_eq!(report(0, None), [false, true]);
    assert_eq!(report(1, None), [false, false]);
}
