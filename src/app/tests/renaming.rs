use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{Key, Modifiers};

use super::driver::Driver;
use crate::app::action::Location;
use crate::language::{LanguageServer, OpenDocument};
use crate::language::rename::{FileEdits, RenameAnswer, RenameReply, RenameRequest};
use crate::language::text::{TextEdit, TextPosition};

/// Stands in for the language server of an extension. The tests decide what it answers.
#[derive(Default)]
pub struct FakeServer {
    pub documents: Mutex<Vec<OpenDocument>>,
    changed_files: Mutex<Vec<PathBuf>>,
    requests: Mutex<Vec<(RenameRequest, RenameReply)>>,
}

impl LanguageServer for FakeServer {
    fn supports(&self, language: &str) -> bool {
        language == "Rust"
    }

    fn update_documents(&self, documents: Vec<OpenDocument>) {
        *self.documents.lock().unwrap() = documents;
    }

    fn files_changed(&self, paths: &[PathBuf]) {
        self.changed_files.lock().unwrap().extend_from_slice(paths);
    }

    fn rename(&self, request: RenameRequest, reply: RenameReply) {
        self.requests.lock().unwrap().push((request, reply));
    }
}

impl FakeServer {
    pub fn install(driver: &mut Driver) -> Arc<Self> {
        let server = Arc::new(Self::default());
        driver.app().language_servers.register(server.clone());
        server
    }

    fn next_request(&self) -> (RenameRequest, RenameReply) {
        self.requests.lock().unwrap().pop().expect("a rename was requested")
    }

    pub fn answer(&self, driver: &mut Driver, answer: RenameAnswer) {
        self.next_request().1.send(answer);
        driver.step();
    }
}

pub fn start_rename(driver: &mut Driver, line: usize, column: usize) {
    driver.app().go_to(&Location { line, columns: column..column });
    driver.step();
    driver.press(Modifiers::NONE, Key::F2);
}

pub fn submit(driver: &mut Driver, name: &str) {
    driver.type_text(name);
    driver.press(Modifiers::NONE, Key::Enter);
}

/// Edits of a file, each given as its line and columns.
fn edits(driver: &Driver, file: &str, places: &[(usize, usize, usize)], text: &str) -> FileEdits {
    let edits = places
        .iter()
        .map(|(line, start, end)| TextEdit {
            start: TextPosition { line: *line, column: *start },
            end: TextPosition { line: *line, column: *end },
            text: text.to_owned(),
        })
        .collect();
    FileEdits { path: driver.path(file), edits }
}

#[test]
fn without_a_language_server_renaming_only_explains_itself() {
    let mut driver = Driver::new(&[("a.rs", "fn a() {}\n"), ("b.py", "b = 1\n")]);
    driver.open("a.rs");
    start_rename(&mut driver, 0, 3);
    assert!(driver.app().symbol_rename.is_none());
    let explains = |driver: &mut Driver, language: &str| {
        driver.app().notifications.texts().iter().any(|text| text.contains(language))
    };
    assert!(explains(&mut driver, "a language server for Rust"));
    FakeServer::install(&mut driver);
    driver.open("b.py");
    start_rename(&mut driver, 0, 0);
    assert!(driver.app().symbol_rename.is_none());
    assert!(explains(&mut driver, "a language server for Python"));
}

#[test]
fn the_edits_of_the_language_server_are_applied() {
    let mut driver = Driver::new(&[
        ("a.rs", "fn helper() { helper(); }\n"),
        ("b.rs", "fn b() { helper(); }\r\n"),
        ("c.rs", "fn c() { helper(); }\n"),
    ]);
    let server = FakeServer::install(&mut driver);
    driver.open("c.rs");
    driver.type_text("/");
    driver.open("a.rs");
    start_rename(&mut driver, 0, 5);
    submit(&mut driver, "assist");
    let (request, reply) = server.next_request();
    assert_eq!(request.path, driver.path("a.rs"));
    assert_eq!(request.position, TextPosition { line: 0, column: 5 });
    assert_eq!(request.new_name, "assist");
    let documents = server.documents.lock().unwrap().clone();
    let unsaved = documents.iter().find(|open| open.path == driver.path("c.rs"));
    assert_eq!(unsaved.unwrap().text.to_string(), "/fn c() { helper(); }\n");
    reply.send(Ok(vec![
        edits(&driver, "a.rs", &[(0, 14, 20), (0, 3, 9)], "assist"),
        edits(&driver, "b.rs", &[(0, 9, 15)], "assist"),
        edits(&driver, "c.rs", &[(0, 10, 16)], "assist"),
    ]));
    driver.step();
    assert!(driver.app().symbol_rename.is_none());
    assert_eq!(driver.text(), "fn assist() { assist(); }\n");
    assert_eq!(driver.read("a.rs"), "fn helper() { helper(); }\n");
    assert_eq!(driver.read("b.rs"), "fn b() { assist(); }\r\n");
    assert!(server.changed_files.lock().unwrap().contains(&driver.path("b.rs")));
    driver.press(Modifiers::CTRL, Key::Z);
    assert_eq!(driver.text(), "fn helper() { helper(); }\n");
    driver.open("c.rs");
    assert_eq!(driver.text(), "/fn c() { assist(); }\n");
}

#[test]
fn a_refused_name_can_be_corrected() {
    let mut driver = Driver::new(&[("a.rs", "fn a() {}\n")]);
    let server = FakeServer::install(&mut driver);
    driver.open("a.rs");
    start_rename(&mut driver, 0, 3);
    submit(&mut driver, "fn");
    server.answer(&mut driver, Err("fn is a keyword".to_owned()));
    assert!(driver.app().symbol_rename.is_some());
    driver.press(Modifiers::CTRL | Modifiers::COMMAND, Key::A);
    submit(&mut driver, "b");
    let answer = Ok(vec![edits(&driver, "a.rs", &[(0, 3, 4)], "b")]);
    server.answer(&mut driver, answer);
    assert_eq!(driver.text(), "fn b() {}\n");
}

#[test]
fn nothing_changes_if_one_file_does_not_fit_or_the_server_gives_up() {
    let mut driver = Driver::new(&[("a.rs", "fn a() {}\n"), ("b.rs", "a();\n")]);
    let server = FakeServer::install(&mut driver);
    driver.open("a.rs");
    start_rename(&mut driver, 0, 3);
    submit(&mut driver, "long");
    let answer = Ok(vec![
        edits(&driver, "b.rs", &[(0, 0, 1)], "long"),
        edits(&driver, "a.rs", &[(7, 3, 4)], "long"),
    ]);
    server.answer(&mut driver, answer);
    assert!(driver.app().symbol_rename.is_some());
    assert_eq!(driver.text(), "fn a() {}\n");
    assert_eq!(driver.read("b.rs"), "a();\n");
    driver.press(Modifiers::NONE, Key::Enter);
    drop(server.next_request());
    driver.step();
    assert!(driver.app().symbol_rename.is_some());
}

#[test]
fn an_answer_after_escape_is_ignored() {
    let mut driver = Driver::new(&[("a.rs", "fn a() {}\n")]);
    let server = FakeServer::install(&mut driver);
    driver.open("a.rs");
    start_rename(&mut driver, 0, 3);
    submit(&mut driver, "b");
    driver.press(Modifiers::NONE, Key::Escape);
    assert!(driver.app().symbol_rename.is_none());
    let answer = Ok(vec![edits(&driver, "a.rs", &[(0, 3, 4)], "b")]);
    server.answer(&mut driver, answer);
    driver.type_text("x");
    assert_eq!(driver.text(), "fn xa() {}\n");
}
