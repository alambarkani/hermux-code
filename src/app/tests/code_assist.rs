use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2};
use ropey::Rope;
use serde_json::{Value, json};

use super::driver::Driver;
use super::extensions::install_rust_extension;
use crate::app::HermuxApp;
use crate::app::action::Location;
use crate::app::command::Command;
use crate::language::code_info::ParameterHints;
use crate::language::locations::CodeLocation;
use crate::language::rename::{RenameReply, RenameRequest};
use crate::language::reply::Reply;
use crate::language::suggestions::{
    DetailsRequest, Suggestion, SuggestionDetails, SuggestionKind, SuggestionRequest, Suggestions, TypingTriggers,
};
use crate::language::text::{CodePosition, TextEdit, TextPosition};
use crate::language::tokens::TokenKind;
use crate::language::{LanguageServer, OpenDocument};

/// Keeps questions until the test answers them.
#[derive(Default)]
struct FakeAssistant {
    text: Mutex<Rope>,
    suggestions: Mutex<Vec<(SuggestionRequest, Reply<Suggestions>)>>,
    details: Mutex<Vec<(DetailsRequest, Reply<SuggestionDetails>)>>,
    parameters: Mutex<Vec<(CodePosition, Reply<Option<ParameterHints>>)>>,
    definitions: Mutex<Vec<(CodePosition, Reply<Vec<CodeLocation>>)>>,
}

impl LanguageServer for FakeAssistant {
    fn supports(&self, language: &str) -> bool {
        language == "Rust"
    }

    fn update_documents(&self, documents: Vec<OpenDocument>) {
        *self.text.lock().unwrap() = documents[0].text.clone();
    }

    fn files_changed(&self, _paths: &[PathBuf]) {}

    fn rename(&self, _request: RenameRequest, _reply: RenameReply) {}

    fn typing_triggers(&self) -> TypingTriggers {
        TypingTriggers { suggestions: vec!['.'], parameters: vec!['(', ','] }
    }

    fn suggest(&self, request: SuggestionRequest, reply: Reply<Suggestions>) {
        self.suggestions.lock().unwrap().push((request, reply));
    }

    fn describe_suggestion(&self, request: DetailsRequest, reply: Reply<SuggestionDetails>) {
        self.details.lock().unwrap().push((request, reply));
    }

    fn explain(&self, at: CodePosition, reply: Reply<Option<String>>) {
        reply.send(Ok((at.position.line == 0).then(|| "```rust\nfn a()\n```\nExplained".to_owned())));
    }

    fn find_definitions(&self, at: CodePosition, reply: Reply<Vec<CodeLocation>>) {
        self.definitions.lock().unwrap().push((at, reply));
    }

    fn parameter_hints(&self, at: CodePosition, reply: Reply<Option<ParameterHints>>) {
        self.parameters.lock().unwrap().push((at, reply));
    }
}

impl FakeAssistant {
    fn install(driver: &mut Driver) -> Arc<Self> {
        let server = Arc::new(Self::default());
        driver.app().language_servers.register(server.clone());
        server
    }

    fn answer(&self, driver: &mut Driver, items: Vec<Suggestion>, is_complete: bool) -> SuggestionRequest {
        let (request, reply) = self.suggestions.lock().unwrap().remove(0);
        let text = self.text.lock().unwrap().clone();
        reply.send(Ok(Suggestions { text, items, is_complete }));
        driver.step();
        request
    }

    fn question_count(&self) -> usize {
        self.suggestions.lock().unwrap().len()
    }
}

fn suggestion(label: &str, inserted: &str) -> Suggestion {
    Suggestion {
        label: label.to_owned(),
        origin: String::new(),
        signature: String::new(),
        kind: SuggestionKind::Function,
        filter_text: label.to_owned(),
        sort_text: label.to_owned(),
        inserted: inserted.to_owned(),
        is_snippet: inserted.contains('$'),
        replaced: None,
        details: SuggestionDetails::default(),
        handle: None,
    }
}

fn import(text: &str) -> SuggestionDetails {
    let start = TextPosition { line: 0, column: 0 };
    let edit = TextEdit { start, end: start, text: text.to_owned() };
    SuggestionDetails { documentation: String::new(), extra_edits: vec![edit] }
}

fn editing(text: &str, line: usize, column: usize) -> (Driver, Arc<FakeAssistant>) {
    let mut driver = Driver::new(&[("a.rs", text)]);
    let server = FakeAssistant::install(&mut driver);
    driver.open("a.rs");
    move_cursor(&mut driver, line, column);
    (driver, server)
}

pub(super) fn move_cursor(driver: &mut Driver, line: usize, column: usize) {
    driver.app().go_to(&Location { line, columns: column..column });
    driver.step();
}

fn labels(driver: &mut Driver) -> Vec<String> {
    driver.app().code_assist.suggested_labels().into_iter().map(str::to_owned).collect()
}

pub(super) fn press(driver: &mut Driver, key: Key) {
    driver.press(Modifiers::NONE, key);
}

#[test]
fn suggestions_follow_the_typed_word_and_are_inserted() {
    let (mut driver, server) = editing("fn a() {\n\n}\n", 1, 0);
    driver.type_text("m");
    assert_eq!(server.text.lock().unwrap().to_string(), "fn a() {\nm\n}\n");
    let items = vec![suggestion("map", "map"), suggestion("mint", "mint"), suggestion("main", "main")];
    let request = server.answer(&mut driver, items, true);
    assert_eq!((request.at.position, request.trigger), (TextPosition { line: 1, column: 1 }, None));
    assert_eq!(labels(&mut driver), ["main", "map", "mint"]);
    driver.type_text("a");
    assert_eq!(labels(&mut driver), ["main", "map"]);
    assert_eq!(server.question_count(), 0);
    press(&mut driver, Key::ArrowDown);
    press(&mut driver, Key::Enter);
    assert_eq!(driver.text(), "fn a() {\nmap\n}\n");
    assert!(labels(&mut driver).is_empty());

    driver.type_text(".");
    let request = server.answer(&mut driver, vec![suggestion("len", "len()")], true);
    assert_eq!(request.trigger, Some('.'));
    driver.click("len");
    assert_eq!(driver.text(), "fn a() {\nmap.len()\n}\n");
    driver.type_text(";");
    assert_eq!(driver.text(), "fn a() {\nmap.len();\n}\n");
}

#[test]
fn keys_only_belong_to_the_list_while_it_is_open() {
    let (mut driver, server) = editing("\n", 0, 0);
    driver.type_text("ab");
    server.answer(&mut driver, vec![suggestion("abc", "abc")], true);
    while server.question_count() > 0 {
        server.answer(&mut driver, vec![suggestion("abc", "abc")], true);
    }
    press(&mut driver, Key::Escape);
    assert!(labels(&mut driver).is_empty());
    press(&mut driver, Key::Enter);
    assert_eq!(driver.text(), "ab\n\n");
    driver.type_text("x");
    server.answer(&mut driver, vec![suggestion("x", "x")], true);
    assert_eq!(labels(&mut driver), ["x"]);
    press(&mut driver, Key::Enter);
    assert_eq!(driver.text(), "ab\nx\n\n", "a finished word does not keep the line from ending");
    driver.type_text("x");
    server.answer(&mut driver, vec![suggestion("xy", "xy")], true);
    press(&mut driver, Key::ArrowLeft);
    assert!(labels(&mut driver).is_empty());
    driver.type_text("1");
    assert_eq!(server.question_count(), 0, "numbers are not names");
}

#[test]
fn incomplete_lists_are_asked_for_again_while_the_old_one_stays() {
    let (mut driver, server) = editing("\n", 0, 0);
    driver.type_text("m");
    driver.type_text("a");
    assert_eq!(server.question_count(), 1);
    server.answer(&mut driver, vec![suggestion("map", "map")], false);
    assert_eq!(labels(&mut driver), ["map"]);
    let request = server.answer(&mut driver, vec![suggestion("map", "map"), suggestion("max", "max")], false);
    assert_eq!(request.at.position.column, 2);
    assert_eq!(labels(&mut driver), ["map", "max"]);
    assert_eq!(server.question_count(), 0);
}

#[test]
fn an_import_is_added_even_if_it_arrives_late() {
    let (mut driver, server) = editing("fn a() {\n    \n}\n", 1, 4);
    driver.type_text("M");
    let map = Suggestion { handle: Some(json!(7)), ..suggestion("Map", "Map(${1:key}, ${2:value})$0") };
    let known = Suggestion { details: import("use b;\n"), ..suggestion("Known", "Known") };
    server.answer(&mut driver, vec![map], true);
    press(&mut driver, Key::Tab);
    assert_eq!(driver.text(), "fn a() {\n    Map(key, value)\n}\n");
    driver.type_text("k");
    let (request, reply) = server.details.lock().unwrap().remove(0);
    assert_eq!((request.handle, request.path), (Value::from(7), driver.path("a.rs")));
    reply.send(Ok(import("use c::Map;\n")));
    driver.step();
    assert_eq!(driver.text(), "use c::Map;\nfn a() {\n    Map(k, value)\n}\n");
    press(&mut driver, Key::Escape);
    move_cursor(&mut driver, 3, 1);
    driver.type_text(" K");
    let count = server.question_count();
    for _ in 1..count {
        server.answer(&mut driver, Vec::new(), true);
    }
    server.answer(&mut driver, vec![known], true);
    press(&mut driver, Key::Enter);
    assert_eq!(driver.text(), "use b;\nuse c::Map;\nfn a() {\n    Map(k, value)\n} Known\n");
    driver.press(Modifiers::CTRL, Key::Z);
    assert_eq!(driver.text(), "use c::Map;\nfn a() {\n    Map(k, value)\n} K\n");
}

#[test]
fn tab_visits_the_parameters_of_an_inserted_call() {
    let (mut driver, server) = editing("\n", 0, 0);
    driver.type_text("f");
    server.answer(&mut driver, vec![suggestion("fun", "fun(${1:a}, ${2:b})$0")], true);
    press(&mut driver, Key::Tab);
    let hints = |current| ParameterHints {
        signature: "fun(a: A, b: B)".to_owned(),
        current_parameter: Some(current),
        documentation: String::new(),
    };
    let (_, reply) = server.parameters.lock().unwrap().pop().expect("hints are requested for the new call");
    reply.send(Ok(Some(hints(4..8))));
    driver.step();
    assert_eq!(driver.app().code_assist.shown_parameter(), Some("a: A"));
    driver.type_text("1");
    press(&mut driver, Key::Tab);
    let mut asked = std::mem::take(&mut *server.parameters.lock().unwrap());
    asked.pop().unwrap().1.send(Ok(Some(hints(10..14))));
    driver.step();
    assert_eq!(driver.app().code_assist.shown_parameter(), Some("b: B"));
    driver.type_text("2");
    press(&mut driver, Key::Tab);
    driver.type_text(";");
    assert_eq!(driver.text(), "fun(1, 2);\n");
    press(&mut driver, Key::Escape);
    assert_eq!(driver.app().code_assist.shown_parameter(), None);
    press(&mut driver, Key::Tab);
    assert!(driver.text().starts_with("fun(1, 2);  "), "Tab indents again");
}

#[test]
fn symbols_are_explained_on_request() {
    let (mut driver, _server) = editing("fn a() {}\nb\n", 0, 3);
    driver.run(Command::ShowExplanation);
    assert!(driver.app().code_assist.is_explaining());
    press(&mut driver, Key::Escape);
    assert!(!driver.app().code_assist.is_explaining());
    move_cursor(&mut driver, 1, 0);
    driver.run(Command::ShowExplanation);
    assert!(driver.app().notifications.texts().iter().any(|text| text.contains("nothing to say")));
}

#[test]
fn without_a_language_server_only_explicit_requests_are_answered() {
    let mut driver = Driver::new(&[("a.rs", "\n")]);
    driver.open("a.rs");
    driver.type_text("ma");
    assert!(driver.app().notifications.texts().is_empty());
    driver.run(Command::ShowSuggestions);
    assert!(driver.app().notifications.texts().iter().any(|text| text.contains("a language server for Rust")));
}

fn definition(driver: &Driver, file: &str, line: usize, column: usize) -> CodeLocation {
    let start = TextPosition { line, column };
    let end = TextPosition { line, column: column + 1 };
    CodeLocation { path: driver.path(file), start, end, line_text: format!("fn in_{line}()") }
}

fn answer_definitions(driver: &mut Driver, server: &FakeAssistant, definitions: Vec<CodeLocation>) -> TextPosition {
    let (at, reply) = server.definitions.lock().unwrap().remove(0);
    reply.send(Ok(definitions));
    driver.step();
    at.position
}

/// The file and the line and column of the cursor.
fn place(driver: &mut Driver) -> (String, (usize, usize)) {
    let app = driver.app();
    let document = &app.buffers.get(app.active_buffer_id().unwrap()).unwrap().document;
    (document.title(), document.line_and_column(document.primary().head))
}

/// The middle of the cursor on the screen.
pub(super) fn cursor_center(driver: &Driver) -> Pos2 {
    let ime = driver.harness.output().platform_output.ime.as_ref();
    ime.expect("the editor has the focus").cursor_rect.center()
}

pub(super) fn ctrl_click(driver: &mut Driver, position: Pos2) {
    driver.harness.hover_at(position);
    driver.harness.event(Event::ModifiersChanged(Modifiers::COMMAND));
    driver.step();
    for pressed in [true, false] {
        let button = PointerButton::Primary;
        driver.harness.event(Event::PointerButton { pos: position, button, pressed, modifiers: Modifiers::COMMAND });
        driver.harness.step();
    }
    driver.harness.event(Event::ModifiersChanged(Modifiers::NONE));
    driver.step();
}

#[test]
fn a_definition_tells_what_it_waits_for() {
    let mut driver = Driver::new(&[("a.rs", "b();\n"), ("b.rs", "fn b() {}\n")]);
    let server = FakeAssistant::install(&mut driver);
    driver.open("a.rs");
    press(&mut driver, Key::F12);
    driver.app().server_activities.insert(0, "C#: Loading Game…".to_owned());
    driver.wait_for_label("The definition opens as soon as the language server is ready. C#: Loading Game…");
    let found = vec![definition(&driver, "b.rs", 0, 3)];
    answer_definitions(&mut driver, &server, found);
    assert_eq!(place(&mut driver), ("b.rs".to_owned(), (0, 3)));
}

#[test]
fn definitions_open_with_a_key_and_the_way_back_is_kept() {
    let mut driver = Driver::new(&[("a.rs", "b();\n"), ("b.rs", "\n\nfn b() {}\nfn b() {}\n")]);
    let server = FakeAssistant::install(&mut driver);
    driver.open("a.rs");
    press(&mut driver, Key::F12);
    let found = vec![definition(&driver, "b.rs", 2, 3)];
    assert_eq!(answer_definitions(&mut driver, &server, found), TextPosition { line: 0, column: 0 });
    assert_eq!(place(&mut driver), ("b.rs".to_owned(), (2, 3)));

    press(&mut driver, Key::F12);
    let found = vec![definition(&driver, "b.rs", 2, 3)];
    answer_definitions(&mut driver, &server, found);
    assert!(driver.app().notifications.texts().iter().any(|text| text.contains("This is the definition")));
    driver.press(Modifiers::ALT, Key::ArrowLeft);
    assert_eq!(place(&mut driver), ("a.rs".to_owned(), (0, 0)));

    press(&mut driver, Key::F12);
    let found = vec![definition(&driver, "b.rs", 2, 3), definition(&driver, "b.rs", 3, 3)];
    answer_definitions(&mut driver, &server, found);
    assert_eq!(place(&mut driver).0, "a.rs", "several definitions are offered as a list");
    press(&mut driver, Key::ArrowDown);
    press(&mut driver, Key::Enter);
    assert_eq!(place(&mut driver), ("b.rs".to_owned(), (3, 3)));
}

#[test]
fn a_late_or_missing_definition_does_not_move_the_cursor() {
    let (mut driver, server) = editing("a b\n\n\n", 0, 0);
    press(&mut driver, Key::F12);
    press(&mut driver, Key::ArrowDown);
    let found = vec![definition(&driver, "a.rs", 2, 0)];
    answer_definitions(&mut driver, &server, found);
    assert_eq!(place(&mut driver).1, (1, 0));
    press(&mut driver, Key::F12);
    answer_definitions(&mut driver, &server, Vec::new());
    assert!(driver.app().notifications.texts().iter().any(|text| text.contains("No definition found")));
}

#[test]
fn ctrl_and_a_click_ask_for_the_definition_of_a_name() {
    let (mut driver, server) = editing("name = 123;\n\nend\n", 0, 9);
    let number = cursor_center(&driver);
    ctrl_click(&mut driver, number);
    assert!(server.definitions.lock().unwrap().is_empty(), "numbers have no definition");
    move_cursor(&mut driver, 0, 2);
    let name = cursor_center(&driver);
    move_cursor(&mut driver, 2, 0);
    ctrl_click(&mut driver, name);
    let found = vec![definition(&driver, "a.rs", 1, 0)];
    let asked = answer_definitions(&mut driver, &server, found);
    assert_eq!((asked.line, (1..=3).contains(&asked.column)), (0, true), "{asked:?}");
    assert_eq!(place(&mut driver).1, (1, 0));
}

const SHAPES: &str = "/// A place.\nstruct Point {\n    size: u32,\n}\n\nimpl Point {\n    /// How much it covers.\n    fn area(&self, by: u32, name: &str) -> u32 {\n        self.size * by + name.len() as u32\n    }\n}\n\nfn main() {\n    let point = Point { size: 2 };\n    \n}\n";

#[test]
#[ignore = "needs the Rust extension next to this repository, with its rust-analyzer"]
fn rust_analyzer_helps_with_writing_code() {
    let mut driver = Driver::new(&[
        ("Cargo.toml", "[package]\nname = \"shapes\"\nedition = \"2024\"\n\n[workspace]\n"),
        ("src/main.rs", SHAPES),
    ]);
    install_rust_extension(&mut driver);
    driver.open("src/main.rs");
    driver.wait_until("rust-analyzer has loaded the project", |app| {
        let buffer = app.buffers.iter().next().unwrap();
        let method = app.theme.code.kind_color(TokenKind::Method);
        buffer.spans(7).iter().any(|span| Some(span.color) == method)
    });
    let screenshot = |driver: &mut Driver, name: &str| {
        driver.step();
        driver.harness.render().unwrap().save(format!("target/screenshots/{name}.png")).unwrap();
    };
    let suggests = |label: &'static str| {
        move |app: &HermuxApp| app.code_assist.suggested_labels().first() == Some(&label)
    };
    move_cursor(&mut driver, 14, 4);
    for typed in ["p", "o", "i", "n", "t", "."] {
        driver.type_text(typed);
    }
    driver.wait_until("members are suggested", |app| app.code_assist.suggested_labels().contains(&"area(…)"));
    driver.type_text("a");
    driver.wait_until("the method is suggested", suggests("area(…)"));
    std::thread::sleep(std::time::Duration::from_millis(300));
    screenshot(&mut driver, "suggestions");
    press(&mut driver, Key::Enter);
    assert!(driver.text().contains("    point.area(by, name)\n"), "{}", driver.text());
    driver.wait_until("the first parameter is hinted", |app| app.code_assist.shown_parameter() == Some("by: u32"));
    driver.type_text("3");
    press(&mut driver, Key::Tab);
    driver.wait_until("the second parameter is hinted", |app| app.code_assist.shown_parameter() == Some("name: &str"));
    screenshot(&mut driver, "parameters");
    driver.type_text("\"x\"");
    press(&mut driver, Key::Escape);
    press(&mut driver, Key::End);
    driver.type_text(";");
    press(&mut driver, Key::Enter);
    for typed in ["H", "a", "s", "h", "M"] {
        driver.type_text(typed);
    }
    driver.wait_until("a type to import is suggested", suggests("HashMap"));
    std::thread::sleep(std::time::Duration::from_millis(300));
    screenshot(&mut driver, "import");
    press(&mut driver, Key::Enter);
    driver.wait_until("the import is added", |app| {
        app.buffers.iter().next().unwrap().document.text().starts_with("use std::collections::HashMap;\n")
    });
    let text = driver.text();
    assert!(text.contains("    point.area(3, \"x\");\n    HashMap\n"), "{text}");

    let line = text.lines().position(|line| line.contains("point.area")).unwrap();
    move_cursor(&mut driver, line, 12);
    let method = cursor_center(&driver);
    driver.harness.hover_at(method);
    driver.wait_until("the method under the pointer is explained", |app| app.code_assist.is_explaining());
    screenshot(&mut driver, "explanation");

    driver.harness.event(Event::ModifiersChanged(Modifiers::COMMAND));
    screenshot(&mut driver, "definition-link");
    ctrl_click(&mut driver, method);
    let declared = text.lines().position(|line| line.contains("fn area")).unwrap();
    driver.wait_until("the method is found", |app| {
        let document = &app.buffers.iter().next().unwrap().document;
        document.line_and_column(document.primary().head) == (declared, 7)
    });
    move_cursor(&mut driver, 0, 24);
    press(&mut driver, Key::F12);
    driver.wait_until("the standard library is opened", |app| app.buffers.iter().count() == 2);
    let (file, (line, _)) = place(&mut driver);
    assert_eq!(file, "map.rs");
    assert!(driver.text().lines().nth(line).unwrap().contains("struct HashMap"));
    screenshot(&mut driver, "definition");
}
