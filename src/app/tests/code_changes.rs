use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{Key, Modifiers};
use serde_json::json;

use super::driver::Driver;
use crate::app::action::Location;
use crate::app::command::Command;
use crate::language::code_actions::{
    CodeAction, CodeActionKind, CodeActionRequest, CodeActionSteps, EditProposal, EditProposalReceiver, ServerHandle,
};
use crate::language::formatting::FormattingRequest;
use crate::language::locations::CodeLocation;
use crate::language::rename::{RenameReply, RenameRequest};
use crate::language::reply::{Pending, Reply};
use crate::language::text::{CodePosition, FileEdits, TextEdit, TextPosition};
use crate::language::{LanguageServer, OpenDocument};
use crate::ui::activity_bar::SideView;

/// Keeps questions until the test answers them.
#[derive(Default)]
struct FakeServer {
    text: Mutex<String>,
    formatting: Mutex<Vec<(FormattingRequest, Reply<Vec<TextEdit>>)>>,
    searches: Mutex<Vec<(CodeActionRequest, Reply<Vec<CodeAction>>)>>,
    choices: Mutex<Vec<(ServerHandle, Reply<CodeActionSteps>)>>,
    commands: Mutex<Vec<(ServerHandle, Reply<()>)>>,
    references: Mutex<Vec<(CodePosition, Reply<Vec<CodeLocation>>)>>,
    edit_receiver: Mutex<Option<EditProposalReceiver>>,
}

impl LanguageServer for FakeServer {
    fn supports(&self, language: &str) -> bool {
        language == "Rust"
    }

    fn update_documents(&self, documents: Vec<OpenDocument>) {
        *self.text.lock().unwrap() = documents.first().map(|open| open.text.to_string()).unwrap_or_default();
    }

    fn files_changed(&self, _paths: &[PathBuf]) {}

    fn rename(&self, _request: RenameRequest, _reply: RenameReply) {}

    fn format(&self, request: FormattingRequest, reply: Reply<Vec<TextEdit>>) {
        self.formatting.lock().unwrap().push((request, reply));
    }

    fn find_code_actions(&self, request: CodeActionRequest, reply: Reply<Vec<CodeAction>>) {
        self.searches.lock().unwrap().push((request, reply));
    }

    fn resolve_code_action(&self, action: ServerHandle, reply: Reply<CodeActionSteps>) {
        self.choices.lock().unwrap().push((action, reply));
    }

    fn run_command(&self, command: ServerHandle, reply: Reply<()>) {
        self.commands.lock().unwrap().push((command, reply));
    }

    fn propose_edits_to(&self, receiver: EditProposalReceiver) {
        *self.edit_receiver.lock().unwrap() = Some(receiver);
    }

    fn find_references(&self, at: CodePosition, reply: Reply<Vec<CodeLocation>>) {
        self.references.lock().unwrap().push((at, reply));
    }
}

fn editing(text: &str) -> (Driver, Arc<FakeServer>) {
    let mut driver = Driver::new(&[("a.rs", text), ("b.rs", "a();\n")]);
    let server = Arc::new(FakeServer::default());
    let (receivers, reports) = crate::app::language_reports::LanguageReports::new(&driver.app().context.clone());
    server.propose_edits_to(receivers.edits);
    driver.app().language_reports = Some(reports);
    driver.app().language_servers.register(server.clone());
    driver.open("a.rs");
    (driver, server)
}

fn next<Q, T>(questions: &Mutex<Vec<(Q, Reply<T>)>>) -> (Q, Reply<T>) {
    questions.lock().unwrap().pop().expect("the server was asked")
}

fn replace(line: usize, columns: std::ops::Range<usize>, text: &str) -> TextEdit {
    let at = |column| TextPosition { line, column };
    TextEdit { start: at(columns.start), end: at(columns.end), text: text.to_owned() }
}

fn format_on_save(driver: &mut Driver) {
    driver.app().settings.format_on_save = true;
}

fn has_message(driver: &mut Driver, message: &str) -> bool {
    driver.app().notifications.texts().iter().any(|text| text.contains(message))
}

#[test]
fn formatting_keeps_the_cursor_in_its_code_and_can_be_undone() {
    let (mut driver, server) = editing("fn a(){\nb();\n}\n");
    driver.app().go_to(&Location { line: 1, columns: 1..1 });
    driver.press(Modifiers::SHIFT | Modifiers::ALT, Key::F);
    let (request, reply) = next(&server.formatting);
    assert_eq!((request.path, request.tab_size, request.uses_spaces), (driver.path("a.rs"), 4, true));
    assert!(request.waits_for_server);
    let start = TextPosition { line: 0, column: 0 };
    let end = TextPosition { line: 3, column: 0 };
    reply.send(Ok(vec![TextEdit { start, end, text: "fn a() {\n    b();\n}\n".to_owned() }]));
    driver.step();
    assert_eq!(driver.text(), "fn a() {\n    b();\n}\n");
    driver.type_text("x");
    assert_eq!(driver.text(), "fn a() {\n    bx();\n}\n");
    driver.press(Modifiers::CTRL, Key::Z);
    driver.press(Modifiers::CTRL, Key::Z);
    assert_eq!(driver.text(), "fn a(){\nb();\n}\n");

    driver.run(Command::FormatDocument);
    next(&server.formatting).1.send(Ok(Vec::new()));
    driver.step();
    assert!(has_message(&mut driver, "already formatted"));
    driver.run(Command::FormatDocument);
    driver.type_text("y");
    next(&server.formatting).1.send(Ok(vec![replace(0, 0..2, "")]));
    driver.step();
    assert!(driver.text().starts_with("fn") && has_message(&mut driver, "Try again"));
}

#[test]
fn files_are_formatted_before_they_are_saved() {
    let (mut driver, server) = editing("fn a(){}\n");
    driver.type_text("/");
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(driver.read("a.rs"), "/fn a(){}\n");
    assert!(server.formatting.lock().unwrap().is_empty());

    format_on_save(&mut driver);
    driver.type_text("/");
    driver.press(Modifiers::CTRL, Key::S);
    driver.press(Modifiers::CTRL, Key::S);
    assert_eq!(driver.read("a.rs"), "/fn a(){}\n");
    let (request, reply) = next(&server.formatting);
    assert!(!request.waits_for_server && server.formatting.lock().unwrap().is_empty());
    reply.send(Ok(vec![replace(0, 8..8, " ")]));
    driver.step();
    assert_eq!(driver.read("a.rs"), "//fn a() {}\n");
    assert!(driver.app().buffers.unsaved().is_empty());
}

#[test]
fn a_file_is_saved_even_if_it_cannot_be_formatted() {
    let (mut driver, server) = editing("fn a(\n");
    format_on_save(&mut driver);
    driver.type_text("1");
    driver.run(Command::SaveAll);
    next(&server.formatting).1.send(Err("expected `)`".to_owned()));
    driver.step();
    assert_eq!(driver.read("a.rs"), "1fn a(\n");
    assert!(!has_message(&mut driver, "expected"));

    driver.type_text("2");
    driver.run(Command::Save);
    let (_, late) = next(&server.formatting);
    driver.wait_until("the file is saved without an answer", |app| app.buffers.unsaved().is_empty());
    assert_eq!(driver.read("a.rs"), "12fn a(\n");
    assert!(has_message(&mut driver, "Saved without formatting"));
    late.send(Ok(vec![replace(0, 0..2, "")]));
    driver.step();
    assert_eq!(driver.text(), "12fn a(\n");

    driver.type_text("3");
    driver.run(Command::Save);
    driver.type_text("4");
    next(&server.formatting).1.send(Ok(vec![replace(0, 0..2, "")]));
    driver.step();
    assert_eq!(driver.read("a.rs"), "1234fn a(\n");
}

#[test]
fn closing_a_file_does_not_wait_for_its_layout() {
    let (mut driver, server) = editing("fn a(){}\n");
    format_on_save(&mut driver);
    driver.type_text("/");
    driver.press(Modifiers::CTRL, Key::S);
    driver.press(Modifiers::CTRL, Key::W);
    assert!(driver.app().dialog.is_none() && driver.tab_titles().is_empty());
    assert_eq!(driver.read("a.rs"), "/fn a(){}\n");
    next(&server.formatting).1.send(Ok(vec![replace(0, 0..1, "")]));
    driver.step();
    assert_eq!(driver.read("a.rs"), "/fn a(){}\n");
}

#[test]
fn auto_save_leaves_the_layout_alone() {
    let (mut driver, server) = editing("fn a(){}\n");
    format_on_save(&mut driver);
    driver.app().settings.auto_save = true;
    driver.type_text("/");
    driver.wait_until("the file is saved", |app| app.buffers.unsaved().is_empty());
    assert_eq!(driver.read("a.rs"), "/fn a(){}\n");
    assert!(server.formatting.lock().unwrap().is_empty());
}

fn action(title: &str) -> CodeAction {
    CodeAction { title: title.to_owned(), kind: CodeActionKind::QuickFix, is_preferred: false, handle: json!(title) }
}

fn choose(driver: &mut Driver, server: &FakeServer, title: &str) -> Reply<CodeActionSteps> {
    driver.press(Modifiers::CTRL, Key::Period);
    next(&server.searches).1.send(Ok(vec![action("Other"), action(title)]));
    driver.step();
    driver.click(title);
    let (handle, reply) = next(&server.choices);
    assert_eq!(handle.handle, json!(title));
    reply
}

fn propose(driver: &mut Driver, server: &FakeServer, files: Vec<FileEdits>) -> Option<Result<(), String>> {
    let (reply, decision) = Pending::new(|| {});
    let receiver = server.edit_receiver.lock().unwrap().clone().unwrap();
    receiver(EditProposal { files, reply });
    driver.step();
    decision.poll()
}

#[test]
fn a_quick_fix_edits_files_and_then_runs_its_command() {
    let (mut driver, server) = editing("fn a() {}\n");
    driver.app().go_to(&Location { line: 0, columns: 3..4 });
    driver.step();
    let edits = |driver: &Driver, name: &str, edit| FileEdits { path: driver.path(name), edits: vec![edit] };
    driver.press(Modifiers::CTRL, Key::Period);
    let (request, _) = next(&server.searches);
    assert_eq!((request.start.column, request.end.column), (3, 4));

    let reply = choose(&mut driver, &server, "Fix it");
    let files = vec![edits(&driver, "a.rs", replace(0, 3..4, "c")), edits(&driver, "b.rs", replace(0, 0..1, "c"))];
    reply.send(Ok(CodeActionSteps { files, command: Some(json!({"command": "tidy"})) }));
    driver.step();
    assert_eq!((driver.text().as_str(), driver.read("b.rs").as_str()), ("fn c() {}\n", "c();\n"));
    assert!(has_message(&mut driver, "Changed 2 files."));
    let (command, done) = next(&server.commands);
    assert_eq!(command.handle["command"], "tidy");

    for expected in ["fn dc() {}\n", "fn ddc() {}\n"] {
        let files = vec![edits(&driver, "a.rs", replace(0, 3..3, "d"))];
        assert_eq!(propose(&mut driver, &server, files), Some(Ok(())));
        assert_eq!(driver.text(), expected);
        assert_eq!(*server.text.lock().unwrap(), expected);
    }
    driver.type_text("x");
    let files = vec![edits(&driver, "a.rs", replace(0, 0..2, ""))];
    assert!(propose(&mut driver, &server, files).unwrap().is_err());
    done.send(Ok(()));
    driver.step();
    let files = vec![edits(&driver, "a.rs", replace(0, 0..2, ""))];
    assert!(propose(&mut driver, &server, files).unwrap().is_err());
    assert!(driver.text().starts_with("fn"));
}

#[test]
fn outdated_and_missing_quick_fixes_change_nothing() {
    let (mut driver, server) = editing("fn a() {}\n");
    let reply = choose(&mut driver, &server, "Fix it");
    driver.type_text("/");
    let files = vec![FileEdits { path: driver.path("a.rs"), edits: vec![replace(0, 0..2, "")] }];
    reply.send(Ok(CodeActionSteps { files, command: None }));
    driver.step();
    assert_eq!(driver.text(), "/fn a() {}\n");
    assert!(has_message(&mut driver, "Try again"));

    driver.run(Command::ShowQuickFixes);
    next(&server.searches).1.send(Ok(Vec::new()));
    driver.step();
    assert!(has_message(&mut driver, "no quick fixes") && driver.app().quick_input.is_none());
}

#[test]
fn references_are_listed_by_file_until_they_are_closed() {
    let (mut driver, server) = editing("fn a() { a(); }\n");
    driver.app().go_to(&Location { line: 0, columns: 3..3 });
    driver.step();
    driver.press(Modifiers::SHIFT, Key::F12);
    assert_eq!(driver.app().side_view, SideView::References);
    assert!(driver.has_label("Looking for a…"));
    let (at, reply) = next(&server.references);
    assert_eq!(at.position, TextPosition { line: 0, column: 3 });
    let location = |name: &str, column: usize, line_text: &str| {
        let at = |column| TextPosition { line: 0, column };
        CodeLocation { path: driver.path(name), start: at(column), end: at(column + 1), line_text: line_text.to_owned() }
    };
    let line = "fn a() { a(); }";
    reply.send(Ok(vec![location("b.rs", 0, "a();"), location("a.rs", 9, line), location("a.rs", 3, line)]));
    driver.step();
    assert!(driver.has_label("a is in 3 places in 2 files."));
    let columns = |driver: &mut Driver| -> Vec<Vec<usize>> {
        let files = driver.app().references.files().iter();
        files.map(|file| file.lines.iter().map(|line| line.columns.start).collect()).collect()
    };
    assert_eq!(columns(&mut driver), [vec![3, 9], vec![0]]);
    driver.click("a();");
    assert_eq!(driver.text(), "a();\n");

    driver.run(Command::ShowExplorer);
    driver.click("References");
    assert_eq!(driver.app().side_view, SideView::References);
    assert!(driver.has_label("a is in 3 places in 2 files.") && server.references.lock().unwrap().is_empty());

    driver.click("Close References");
    assert_eq!(driver.app().side_view, SideView::Explorer);
    assert!(!driver.has_label("References"));
    driver.app().go_to(&Location { line: 0, columns: 4..4 });
    driver.run(Command::FindReferences);
    assert!(has_message(&mut driver, "Put the cursor on a name"));
}

#[test]
fn references_do_not_wait_for_a_server_that_was_stopped() {
    let (mut driver, server) = editing("fn a() {}\n");
    driver.app().go_to(&Location { line: 0, columns: 3..3 });
    driver.run(Command::FindReferences);
    driver.run(Command::ReloadExtensions);
    assert!(driver.has_label("The language server was stopped."));
    drop(server);
}

/// Asks again until the server has understood the project.
pub(super) fn wait_for_quick_fix(driver: &mut Driver, title: &str) {
    for _ in 0..200 {
        driver.app().quick_input = None;
        driver.run(Command::ShowQuickFixes);
        driver.wait_until("the server has answered", |app| !app.is_waiting_for_code_action());
        if driver.has_label(title) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    panic!("{title} was never offered, messages: {:?}", driver.app().notifications.texts());
}

pub(super) fn wait_for_references(driver: &mut Driver, count: usize) {
    let found = |app: &crate::app::HermuxApp| app.references.files().iter().map(|file| file.lines.len()).sum::<usize>();
    for _ in 0..100 {
        driver.run(Command::FindReferences);
        std::thread::sleep(std::time::Duration::from_millis(200));
        driver.step();
        if found(driver.app()) == count {
            return;
        }
    }
    panic!("found {} references", found(driver.app()));
}

#[test]
#[ignore = "needs the Rust extension next to this repository, with its rust-analyzer, and rustfmt"]
fn rust_analyzer_formats_fixes_and_finds_references() {
    let mut driver = Driver::new(&[
        ("Cargo.toml", "[package]\nname = \"shapes\"\nedition = \"2024\"\n\n[workspace]\n"),
        ("src/main.rs", "mod area;\n\nfn main() {\n    let m: HashMap<u8, u8> = area::of(1);\n}\n"),
        ("src/area.rs", "pub fn of(a: u8) -> T {\n    of(a)\n}\n"),
    ]);
    super::extensions::install_rust_extension(&mut driver);
    driver.open("src/main.rs");
    driver.app().go_to(&Location { line: 3, columns: 13..13 });
    driver.step();
    wait_for_quick_fix(&mut driver, "Import `std::collections::HashMap`");
    super::screenshots::save(&mut driver, "quick-fixes");
    driver.click("Import `std::collections::HashMap`");
    driver.wait_until("the import is added", |app| {
        app.buffers.iter().next().unwrap().document.text().contains("use std::collections::HashMap;")
    });
    let line = driver.text().lines().position(|line| line.contains("area::of")).unwrap();
    driver.app().go_to(&Location { line, columns: 36..36 });
    driver.step();
    wait_for_references(&mut driver, 3);
    super::screenshots::save(&mut driver, "references");

    driver.app().go_to(&Location { line, columns: 0..4 });
    driver.press(Modifiers::NONE, Key::Delete);
    format_on_save(&mut driver);
    driver.run(Command::Save);
    driver.wait_until("the file is saved", |app| app.buffers.unsaved().is_empty());
    assert!(driver.read("src/main.rs").contains("\n    let m: HashMap"), "{}", driver.read("src/main.rs"));
}

#[test]
#[ignore = "needs gopls and Go, and may time out until Go has filled its cache"]
fn gopls_formats_and_changes_code_with_commands() {
    let mut driver = Driver::new(&[
        ("go.mod", "module example.com/shapes\n\ngo 1.21\n"),
        ("main.go", "package main\n\nfunc main() {\nsize := 1 + 2\n\tprintln(size)\n}\n"),
    ]);
    let manifest = r#"(name: "Go", language_servers: [(command: "gopls", languages: {"Go": "go"})])"#;
    driver.install_extension("test", manifest);
    driver.open("main.go");
    driver.run(Command::FormatDocument);
    driver.wait_until("the file is formatted", |app| {
        app.buffers.iter().next().unwrap().document.text().contains("\n\tsize := 1 + 2\n")
    });
    driver.app().go_to(&Location { line: 3, columns: 1..14 });
    driver.step();
    wait_for_quick_fix(&mut driver, "Extract function");
    driver.click("Extract function");
    driver.wait_until("the function is extracted", |app| {
        app.buffers.iter().next().unwrap().document.text().contains("func newFunction() int")
    });
    driver.app().go_to(&Location { line: 3, columns: 2..2 });
    driver.step();
    wait_for_references(&mut driver, 2);
}
