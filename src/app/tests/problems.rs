use eframe::egui::{Key, Modifiers};
use ropey::Rope;

use super::driver::Driver;
use super::extensions::install_rust_extension;
use crate::app::HermuxApp;
use crate::app::command::Command;
use crate::editor::selection::Selection;
use crate::language::problems::{FileProblems, Problem, Severity};
use crate::language::text::TextPosition;

fn problem(severity: Severity, line: usize, columns: std::ops::Range<usize>, message: &str) -> Problem {
    let at = |column| TextPosition { line, column };
    Problem {
        start: at(columns.start),
        end: at(columns.end),
        severity,
        message: message.to_owned(),
        origin: "rustc E1".to_owned(),
    }
}

fn report(driver: &mut Driver, file: &str, text: &str, problems: Vec<Problem>) {
    let path = driver.path(file);
    driver.app().problems.replace(FileProblems { path, text: Rope::from_str(text), problems });
    driver.step();
}

fn active_problems(driver: &mut Driver) -> Vec<(usize, String)> {
    let app = driver.app();
    let buffer = app.buffers.get(app.active_buffer_id().unwrap()).unwrap();
    buffer.problems().into_iter().map(|(offset, problem)| (offset, problem.message.clone())).collect()
}

fn cursor(driver: &mut Driver) -> (usize, usize) {
    let app = driver.app();
    let document = &app.buffers.get(app.active_buffer_id().unwrap()).unwrap().document;
    document.line_and_column(document.primary().head)
}

const TEXT: &str = "one\ntwo\nthree\n";

#[test]
fn problems_follow_the_text_and_can_be_visited() {
    let mut driver = Driver::new(&[("a.txt", TEXT)]);
    let problems = vec![
        problem(Severity::Warning, 2, 0..5, "third"),
        problem(Severity::Error, 0, 1..3, "a *first* one\nwith details"),
    ];
    report(&mut driver, "a.txt", TEXT, problems);
    driver.open("a.txt");
    assert_eq!(active_problems(&mut driver), [(1, "a *first* one\nwith details".to_owned()), (8, "third".to_owned())]);
    assert!(driver.has_label("1"), "the status bar counts errors and warnings");

    driver.app().go_to(&crate::app::action::Location { line: 0, columns: 0..0 });
    driver.step();
    driver.press(Modifiers::NONE, Key::Enter);
    assert_eq!(active_problems(&mut driver)[1].0, 9);
    driver.press(Modifiers::NONE, Key::F8);
    assert_eq!(cursor(&mut driver), (1, 1));
    driver.press(Modifiers::NONE, Key::F8);
    assert_eq!(cursor(&mut driver), (3, 0));
    driver.press(Modifiers::NONE, Key::F8);
    assert_eq!(cursor(&mut driver), (1, 1));
    driver.press(Modifiers::SHIFT, Key::F8);
    assert_eq!(cursor(&mut driver), (3, 0));

    report(&mut driver, "a.txt", TEXT, Vec::new());
    assert!(active_problems(&mut driver).is_empty());
    driver.press(Modifiers::NONE, Key::F8);
    assert!(driver.app().notifications.texts().iter().any(|text| text.contains("No errors or warnings")));
}

#[test]
fn the_list_has_the_problems_of_all_files_with_errors_first() {
    let mut driver = Driver::new(&[("a.txt", TEXT), ("b.txt", TEXT)]);
    driver.open("a.txt");
    report(&mut driver, "a.txt", TEXT, vec![problem(Severity::Warning, 0, 0..3, "unused")]);
    report(&mut driver, "b.txt", TEXT, vec![problem(Severity::Error, 1, 1..3, "wrong")]);
    driver.run(Command::ShowProblems);
    assert!(driver.has_label("wrong") && driver.has_label("unused"));
    driver.press(Modifiers::NONE, Key::Enter);
    assert_eq!(cursor(&mut driver), (1, 1));
    assert_eq!(active_problems(&mut driver), [(5, "wrong".to_owned())]);
}

const BROKEN: &str = "fn double(number: u32) -> u32 {\n    number * 2\n}\n\nfn main() {\n    let unused = 1;\n    let text = \"x\";\n    double(text);\n    missing();\n}\n";

#[test]
#[ignore = "needs the Rust extension next to this repository, with its rust-analyzer"]
fn rust_analyzer_reports_errors_while_typing_and_after_saving() {
    let mut driver = Driver::new(&[
        ("Cargo.toml", "[package]\nname = \"broken\"\nedition = \"2024\"\n\n[workspace]\n"),
        ("src/main.rs", BROKEN),
    ]);
    install_rust_extension(&mut driver);
    driver.open("src/main.rs");
    let lines_of = |app: &HermuxApp, severity: Severity| -> Vec<usize> {
        let buffer = app.buffers.iter().next().unwrap();
        let problems = buffer.problems().into_iter().filter(|(_, problem)| problem.severity == severity);
        problems.map(|(offset, _)| buffer.document.line_of(offset)).collect()
    };
    let has_origin = |app: &HermuxApp, origin: &str| {
        let buffer = app.buffers.iter().next().unwrap();
        buffer.problems().iter().any(|(_, problem)| problem.origin.contains(origin))
    };
    driver.wait_until("errors are found without saving", |app| {
        let errors = lines_of(app, Severity::Error);
        errors.contains(&7) && errors.contains(&8)
    });
    driver.run(Command::Save);
    driver.wait_until("the compiler has been asked", |app| has_origin(app, "rustc"));
    driver.run(Command::GoToNextProblem);
    driver.press(Modifiers::NONE, Key::F8);
    driver.wait_until("the problem is explained", |app| app.code_assist.is_explaining());
    driver.step();
    driver.harness.render().unwrap().save("target/screenshots/problems.png").unwrap();
    driver.run(Command::ShowProblems);
    driver.harness.render().unwrap().save("target/screenshots/problem-list.png").unwrap();
    driver.press(Modifiers::NONE, Key::Escape);

    let fixed = "fn main() {}\n";
    let app = driver.app();
    let id = app.active_buffer_id().unwrap();
    let document = &mut app.buffers.get_mut(id).unwrap().document;
    document.set_selection(Selection::new(0, document.rope().len_chars()));
    document.insert(fixed);
    driver.step();
    driver.run(Command::Save);
    driver.wait_until("nothing is wrong any more", |app| app.problems.count(Severity::Error) == 0);
}
