use std::fs;
use std::io::BufReader;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossbeam_channel::{Receiver, unbounded};
use ropey::Rope;
use serde_json::json;
use tempfile::TempDir;

use super::documents::uri_of;
use super::messages::{read_message, write_message};
use super::*;
use crate::process::launcher::Launched;
use crate::language::code_actions::{CodeActionRequest, EditProposal, ServerHandle};
use crate::language::formatting::FormattingRequest;
use crate::language::problems::FileProblems;
use crate::language::rename::{PendingRename, RenameAnswer};
use crate::language::reply::{Pending, Reply};
use crate::language::suggestions::{DetailsRequest, SuggestionRequest};
use crate::language::text::{CodePosition, TextPosition};

const TIMEOUT: Duration = Duration::from_secs(10);

/// The server's side of a connection, driven by a test.
struct Peer {
    input: BufReader<std::io::PipeReader>,
    output: std::io::PipeWriter,
}

impl Peer {
    fn receive(&mut self) -> Value {
        read_message(&mut self.input).unwrap().expect("the client sends something")
    }

    fn expect(&mut self, method: &str) -> Value {
        let message = self.receive();
        assert_eq!(message["method"], method, "{message}");
        message
    }

    fn send(&mut self, message: Value) {
        write_message(&mut self.output, &message).unwrap();
    }

    fn answer(&mut self, request: &Value, result: Value) {
        self.send(json!({"jsonrpc": "2.0", "id": request["id"], "result": result}));
    }

    fn initialize(&mut self, capabilities: Value) -> Value {
        let request = self.expect("initialize");
        self.answer(&request, json!({"capabilities": capabilities}));
        self.expect("initialized");
        self.expect("workspace/didChangeConfiguration");
        request
    }
}

fn workspace(root: Option<&Path>) -> Workspace {
    Workspace { root: root.map(Path::to_path_buf), fallback_encoding: TextEncoding::WESTERN }
}

struct Fixture {
    folder: TempDir,
    server: LspServer,
    peers: Receiver<Peer>,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (sender, peers) = unbounded();
        let launch: Launch = Box::new(move || {
            let (client_output, input) = std::io::pipe().unwrap();
            let (output, server_output) = std::io::pipe().unwrap();
            sender
                .send(Peer { input: BufReader::new(client_output), output: server_output })
                .unwrap();
            Ok(Launched { input: Box::new(input), output: Box::new(output), process: None })
        });
        let server = LspServer::with_launcher(config(folder.path()), workspace(Some(folder.path())), launch);
        Self { folder, server, peers }
    }

    fn peer(&self) -> Peer {
        self.peers.recv_timeout(TIMEOUT).expect("the server is started")
    }

    fn open(&self, name: &str, text: &str) -> OpenDocument {
        OpenDocument {
            path: self.folder.path().join(name),
            language: "Rust".to_owned(),
            text: Rope::from_str(text),
        }
    }

    fn rename(&self, name: &str, column: usize) -> Receiver<RenameAnswer> {
        let (sender, receiver) = unbounded();
        let pending: Arc<Mutex<Option<PendingRename>>> = Arc::default();
        let answered = Arc::clone(&pending);
        let (reply, answer) = PendingRename::new(move || {
            let answer = answered.lock().unwrap().as_ref().and_then(PendingRename::poll);
            sender.send(answer.expect("there is an answer")).unwrap();
        });
        *pending.lock().unwrap() = Some(answer);
        let request = RenameRequest {
            path: self.folder.path().join(name),
            position: TextPosition { line: 0, column },
            new_name: "new".to_owned(),
        };
        self.server.rename(request, reply);
        receiver
    }
}

fn config(folder: &Path) -> ServerConfig {
    ServerConfig {
        name: "Fake".to_owned(),
        command: "fake".to_owned(),
        arguments: Vec::new(),
        environment: HashMap::new(),
        languages: HashMap::from([("Rust".to_owned(), "rust".to_owned())]),
        token_kinds: HashMap::from([("magic".to_owned(), TokenKind::Macro)]),
        initialization_options: json!({"fast": true}),
        settings: json!({"fake": {"level": 3}}),
        is_supplement: false,
        extension_folder: folder.to_path_buf(),
    }
}

fn answer_of(receiver: &Receiver<RenameAnswer>) -> RenameAnswer {
    receiver.recv_timeout(TIMEOUT).expect("the rename is answered")
}

#[test]
fn a_rename_waits_for_the_server_and_covers_open_and_closed_files() {
    let fixture = Fixture::new();
    fs::write(fixture.folder.path().join("closed.rs"), "é old\r\n").unwrap();
    fixture.server.update_documents(vec![fixture.open("a.rs", "😀 old")]);
    let answer = fixture.rename("a.rs", 3);
    let mut peer = fixture.peer();
    let initialize = peer.initialize(json!({"renameProvider": {"prepareProvider": true}}));
    assert_eq!(initialize["params"]["rootUri"], json!(uri_of(fixture.folder.path()).unwrap()));
    assert_eq!(initialize["params"]["initializationOptions"]["fast"], true);
    let opened = peer.expect("textDocument/didOpen");
    assert_eq!(opened["params"]["textDocument"]["languageId"], "rust");
    assert_eq!(opened["params"]["textDocument"]["text"], "😀 old");
    let rename = peer.expect("textDocument/rename");
    assert_eq!(rename["params"]["position"], json!({"line": 0, "character": 4}));
    let edit = |start: usize| {
        json!([{
            "range": {"start": {"line": 0, "character": start}, "end": {"line": 0, "character": start + 3}},
            "newText": "new",
        }])
    };
    let uri = |name: &str| uri_of(&fixture.folder.path().join(name)).unwrap();
    let edits = json!({"documentChanges": [
        {"textDocument": {"uri": uri("a.rs"), "version": 1}, "edits": edit(3)},
        {"textDocument": {"uri": uri("closed.rs"), "version": null}, "edits": edit(2)},
    ]});
    peer.answer(&rename, edits);
    let files = answer_of(&answer).unwrap();
    let columns: Vec<_> = files.iter().map(|file| (file.edits[0].start.column, file.edits[0].end.column)).collect();
    assert_eq!(columns, [(2, 5), (2, 5)]);
}

#[test]
fn changes_and_questions_are_exchanged() {
    let fixture = Fixture::new();
    fixture.server.update_documents(vec![fixture.open("a.rs", "one")]);
    let mut peer = fixture.peer();
    peer.initialize(json!({}));
    peer.expect("textDocument/didOpen");
    fixture.server.update_documents(vec![fixture.open("a.rs", "two")]);
    let change = peer.expect("textDocument/didChange");
    assert_eq!(change["params"]["textDocument"]["version"], 2);
    assert_eq!(change["params"]["contentChanges"][0]["text"], "two");

    let items = json!({"items": [{"section": "fake.level"}, {"section": "other"}]});
    peer.send(json!({"jsonrpc": "2.0", "id": "q", "method": "workspace/configuration", "params": items}));
    let answer = peer.receive();
    assert_eq!((&answer["id"], &answer["result"]), (&json!("q"), &json!([3, null])));
    peer.send(json!({"jsonrpc": "2.0", "id": 9, "method": "unknown/request"}));
    assert!(peer.receive()["error"].is_object());

    let git_index = fixture.folder.path().join(".git/index");
    fixture.server.files_changed(&[git_index, fixture.folder.path().join("gone.rs")]);
    let changes = peer.expect("workspace/didChangeWatchedFiles");
    assert_eq!(changes["params"]["changes"].as_array().unwrap().len(), 1);
    assert_eq!(changes["params"]["changes"][0]["type"], 3);

    assert!(answer_of(&fixture.rename("a.rs", 0)).unwrap_err().contains("cannot rename"));
    drop(fixture.server);
    peer.expect("shutdown");
    peer.expect("exit");
    assert_eq!(read_message(&mut peer.input).unwrap(), None);
}

#[test]
fn a_crash_is_reported_and_the_next_rename_starts_the_server_again() {
    let fixture = Fixture::new();
    fixture.server.update_documents(vec![fixture.open("a.rs", "old")]);
    let mut peer = fixture.peer();
    peer.initialize(json!({"renameProvider": true}));
    peer.expect("textDocument/didOpen");
    let answer = fixture.rename("a.rs", 0);
    let request = peer.expect("textDocument/rename");
    peer.send(json!({"jsonrpc": "2.0", "id": request["id"], "error": {"code": 1, "message": "not here"}}));
    assert_eq!(answer_of(&answer).unwrap_err(), "not here");
    let answer = fixture.rename("a.rs", 0);
    peer.expect("textDocument/rename");
    drop(peer);
    assert!(answer_of(&answer).unwrap_err().contains("has stopped"));

    fixture.server.update_documents(vec![fixture.open("a.rs", "older")]);
    let answer = fixture.rename("a.rs", 0);
    let mut peer = fixture.peer();
    peer.initialize(json!({"renameProvider": true}));
    let opened = peer.expect("textDocument/didOpen");
    assert_eq!(opened["params"]["textDocument"]["text"], "older");
    let request = peer.expect("textDocument/rename");
    peer.answer(&request, Value::Null);
    assert!(answer_of(&answer).unwrap_err().contains("nothing to change"));
    assert!(fixture.peers.is_empty());
}

#[test]
fn a_missing_program_is_only_tried_again_for_a_rename() {
    let folder = tempfile::tempdir().unwrap();
    let attempts = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&attempts);
    let launch: Launch = Box::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        Err("not installed".to_owned())
    });
    let (_, peers) = unbounded();
    let server = LspServer::with_launcher(config(folder.path()), workspace(None), launch);
    let fixture = Fixture { folder, server, peers };
    for text in ["a", "ab", "abc"] {
        fixture.server.update_documents(vec![fixture.open("a.rs", text)]);
    }
    assert_eq!(answer_of(&fixture.rename("a.rs", 0)).unwrap_err(), "not installed");
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

#[test]
fn tokens_are_sent_after_changes_but_not_while_the_project_loads() {
    let fixture = Fixture::new();
    let (sender, arrived) = unbounded();
    fixture.server.send_tokens_to(Arc::new(move |tokens| sender.send(tokens).unwrap()));
    fixture.server.update_documents(vec![fixture.open("a.rs", "one two")]);
    let mut peer = fixture.peer();
    let legend = json!({"tokenTypes": ["function", "magic"], "tokenModifiers": []});
    let initialize = peer.initialize(json!({"semanticTokensProvider": {"full": {"delta": true}, "legend": legend}}));
    assert_eq!(initialize["params"]["capabilities"]["textDocument"]["semanticTokens"]["requests"]["full"], true);
    peer.expect("textDocument/didOpen");
    let status = |quiescent: bool| {
        json!({"jsonrpc": "2.0", "method": "experimental/serverStatus", "params": {"quiescent": quiescent}})
    };
    let one_token = |kind: usize| json!({"data": [0, 4, 3, kind, 0]});

    let guess = peer.expect("textDocument/semanticTokens/full");
    peer.send(status(false));
    peer.answer(&guess, one_token(0));
    peer.send(status(true));
    let request = peer.expect("textDocument/semanticTokens/full");
    peer.answer(&request, one_token(1));
    let tokens = arrived.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(tokens.path, fixture.folder.path().join("a.rs"));
    assert_eq!((tokens.lines[0][0].range.clone(), tokens.lines[0][0].kind), (4..7, TokenKind::Macro));

    fixture.server.update_documents(vec![fixture.open("a.rs", "new two")]);
    peer.expect("textDocument/didChange");
    let request = peer.expect("textDocument/semanticTokens/full");
    peer.answer(&request, one_token(0));
    let tokens = arrived.recv_timeout(TIMEOUT).unwrap();
    assert_eq!((tokens.text.to_string().as_str(), tokens.lines[0][0].kind), ("new two", TokenKind::Function));

    peer.send(json!({"jsonrpc": "2.0", "id": 5, "method": "workspace/semanticTokens/refresh"}));
    assert_eq!(peer.receive()["result"], Value::Null);
    peer.expect("textDocument/semanticTokens/full");
}

#[test]
fn a_busy_server_tells_what_it_does_until_it_is_ready_or_gone() {
    let fixture = Fixture::new();
    let (sender, arrived) = unbounded();
    fixture.server.report_activity_to(Arc::new(move |activity| sender.send(activity).unwrap()));
    let next = || arrived.recv_timeout(TIMEOUT).unwrap();
    fixture.server.update_documents(vec![fixture.open("a.rs", "one")]);
    let mut peer = fixture.peer();
    assert_eq!(next().unwrap(), "Fake: Starting…");
    let initialize = peer.initialize(json!({}));
    assert_eq!(initialize["params"]["capabilities"]["window"]["workDoneProgress"], true);
    assert_eq!(next(), None);

    let status = |quiescent: bool| {
        json!({"jsonrpc": "2.0", "method": "experimental/serverStatus", "params": {"quiescent": quiescent}})
    };
    let progress = |value: Value| json!({"jsonrpc": "2.0", "method": "$/progress", "params": {"token": "a", "value": value}});
    peer.send(status(false));
    assert_eq!(next().unwrap(), "Fake: Loading Project…");
    peer.send(progress(json!({"kind": "begin", "title": "Indexing", "percentage": 10})));
    assert_eq!(next().unwrap(), "Fake: Indexing 10%");
    peer.send(progress(json!({"kind": "end"})));
    assert_eq!(next().unwrap(), "Fake: Loading Project…");
    peer.send(status(true));
    assert_eq!(next(), None);

    peer.send(progress(json!({"kind": "begin", "title": "Checking"})));
    assert_eq!(next().unwrap(), "Fake: Checking…");
    drop(peer);
    assert_eq!(next(), None);
}

fn question<T: Send + 'static>(ask: impl FnOnce(Reply<T>)) -> Result<T, String> {
    let (sender, woken) = unbounded();
    let (reply, pending) = Pending::new(move || sender.send(()).unwrap());
    ask(reply);
    woken.recv_timeout(TIMEOUT).expect("the question is answered");
    pending.poll().unwrap()
}

#[test]
fn suggestions_and_explanations_are_asked_for_at_a_position() {
    let fixture = Fixture::new();
    fixture.server.update_documents(vec![fixture.open("a.rs", "😀.a")]);
    let mut peer = fixture.peer();
    peer.initialize(json!({
        "completionProvider": {"triggerCharacters": [".", ":"], "resolveProvider": true},
        "signatureHelpProvider": {"triggerCharacters": ["("]},
        "hoverProvider": true,
    }));
    peer.expect("textDocument/didOpen");
    let triggers = fixture.server.typing_triggers();
    assert_eq!((triggers.suggestions, triggers.parameters), (vec!['.', ':'], vec!['(']));
    let at = CodePosition { path: fixture.folder.path().join("a.rs"), position: TextPosition { line: 0, column: 2 } };

    let answering = thread::spawn(move || {
        let request = peer.expect("textDocument/completion");
        assert_eq!(request["params"]["position"], json!({"line": 0, "character": 3}));
        assert_eq!(request["params"]["context"], json!({"triggerKind": 2, "triggerCharacter": "."}));
        peer.answer(&request, json!([{"label": "area", "data": 7}]));
        let request = peer.expect("completionItem/resolve");
        assert_eq!(request["params"], json!({"label": "area", "data": 7}));
        peer.answer(&request, json!({"label": "area", "documentation": "The area."}));
        let request = peer.expect("textDocument/hover");
        peer.answer(&request, json!({"contents": "a *value*"}));
        let request = peer.expect("textDocument/signatureHelp");
        peer.answer(&request, Value::Null);
        peer
    });
    let request = SuggestionRequest { at: at.clone(), trigger: Some('.') };
    let suggestions = question(|reply| fixture.server.suggest(request, reply)).unwrap();
    let handle = suggestions.items[0].handle.clone().unwrap();
    let request = DetailsRequest { path: at.path.clone(), handle };
    let details = question(|reply| fixture.server.describe_suggestion(request, reply)).unwrap();
    assert_eq!(details.documentation, "The area.");
    let explanation = question(|reply| fixture.server.explain(at.clone(), reply)).unwrap();
    assert_eq!(explanation.as_deref(), Some("a *value*"));
    assert_eq!(question(|reply| fixture.server.parameter_hints(at, reply)), Ok(None));
    answering.join().unwrap();
}

#[test]
fn a_starting_server_only_keeps_renames_waiting() {
    let fixture = Fixture::new();
    fixture.server.update_documents(vec![fixture.open("a.rs", "a")]);
    let _peer = fixture.peer();
    let at = CodePosition { path: fixture.folder.path().join("a.rs"), position: TextPosition { line: 0, column: 0 } };
    let refusal = question(|reply| fixture.server.explain(at, reply)).unwrap_err();
    assert!(refusal.contains("still starting"));
}

#[test]
fn problems_are_passed_on_until_they_are_gone_or_the_server_is() {
    let fixture = Fixture::new();
    fs::write(fixture.folder.path().join("closed.rs"), "é old\r\n").unwrap();
    let (sender, reports) = unbounded();
    fixture.server.send_problems_to(Arc::new(move |problems: FileProblems| sender.send(problems).unwrap()));
    fixture.server.update_documents(vec![fixture.open("a.rs", "😀 a")]);
    let mut peer = fixture.peer();
    peer.initialize(json!({"textDocumentSync": {"save": {"includeText": false}}}));
    peer.expect("textDocument/didOpen");
    fixture.server.file_saved(&fixture.folder.path().join("a.rs"));
    let saved = peer.expect("textDocument/didSave");
    let uri = |name: &str| uri_of(&fixture.folder.path().join(name)).unwrap();
    assert_eq!(saved["params"], json!({"textDocument": {"uri": uri("a.rs")}}));

    let mut publish = |name: &str, columns: &[usize]| {
        let diagnostics: Vec<Value> = columns
            .iter()
            .map(|column| {
                let range = json!({"start": {"line": 0, "character": column}, "end": {"line": 0, "character": column + 1}});
                json!({"range": range, "severity": 2, "message": "unused"})
            })
            .collect();
        let parameters = json!({"uri": uri(name), "diagnostics": diagnostics});
        peer.send(json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": parameters}));
    };
    publish("b.rs", &[]);
    publish("a.rs", &[3]);
    publish("closed.rs", &[2]);
    publish("a.rs", &[]);
    let next = || {
        let report = reports.recv_timeout(TIMEOUT).unwrap();
        let columns: Vec<usize> = report.problems.iter().map(|problem| problem.start.column).collect();
        (report.path.file_name().unwrap().to_string_lossy().into_owned(), columns)
    };
    assert_eq!(next(), ("a.rs".to_owned(), vec![2]));
    assert_eq!(next(), ("closed.rs".to_owned(), vec![2]));
    assert_eq!(next(), ("a.rs".to_owned(), vec![]));
    drop(peer);
    assert_eq!(next(), ("closed.rs".to_owned(), vec![]));
}

#[test]
fn interrupted_questions_are_repeated_while_the_text_stays() {
    let fixture = Fixture::new();
    fixture.server.update_documents(vec![fixture.open("a.rs", "a")]);
    let mut peer = fixture.peer();
    peer.initialize(json!({"hoverProvider": true}));
    peer.expect("textDocument/didOpen");
    let at = CodePosition { path: fixture.folder.path().join("a.rs"), position: TextPosition { line: 0, column: 0 } };
    let ask = || {
        let (sender, woken) = unbounded();
        let (reply, pending) = Pending::new(move || sender.send(()).unwrap());
        fixture.server.explain(at.clone(), reply);
        move || {
            woken.recv_timeout(TIMEOUT).expect("the question is answered");
            pending.poll().unwrap()
        }
    };
    let interrupt = |peer: &mut Peer, request: &Value| {
        let error = json!({"code": -32801, "message": "content modified"});
        peer.send(json!({"jsonrpc": "2.0", "id": request["id"], "error": error}));
    };
    let answer = ask();
    let first = peer.expect("textDocument/hover");
    interrupt(&mut peer, &first);
    let second = peer.expect("textDocument/hover");
    assert_eq!(first["params"], second["params"]);
    peer.answer(&second, json!({"contents": "a"}));
    assert_eq!(answer(), Ok(Some("a".to_owned())));

    let answer = ask();
    let request = peer.expect("textDocument/hover");
    fixture.server.update_documents(vec![fixture.open("a.rs", "b a")]);
    peer.expect("textDocument/didChange");
    interrupt(&mut peer, &request);
    assert!(answer().is_err());
}

#[test]
fn formatting_and_references_are_asked_for() {
    let fixture = Fixture::new();
    fixture.server.update_documents(vec![fixture.open("a.rs", "fn a(){ a() }")]);
    let mut peer = fixture.peer();
    peer.initialize(json!({"documentFormattingProvider": true, "referencesProvider": {}}));
    peer.expect("textDocument/didOpen");
    let path = fixture.folder.path().join("a.rs");
    let uri = uri_of(&path).unwrap();
    let range = |start: usize, end: usize| {
        json!({"start": {"line": 0, "character": start}, "end": {"line": 0, "character": end}})
    };
    let answering = thread::spawn(move || {
        let request = peer.expect("textDocument/formatting");
        assert_eq!(request["params"]["options"], json!({"tabSize": 2, "insertSpaces": false}));
        peer.answer(&request, json!([{"range": range(6, 6), "newText": " "}]));
        let request = peer.expect("textDocument/references");
        assert_eq!(request["params"]["context"], json!({"includeDeclaration": true}));
        peer.answer(&request, json!([{"uri": uri, "range": range(3, 4)}, {"uri": uri, "range": range(8, 9)}]));
        peer
    });
    let request = FormattingRequest { path: path.clone(), tab_size: 2, uses_spaces: false, waits_for_server: true };
    let edits = question(|reply| fixture.server.format(request, reply)).unwrap();
    assert_eq!((edits[0].start.column, edits[0].text.as_str()), (6, " "));
    let at = CodePosition { path, position: TextPosition { line: 0, column: 3 } };
    let references = question(|reply| fixture.server.find_references(at, reply)).unwrap();
    let columns: Vec<usize> = references.iter().map(|reference| reference.start.column).collect();
    assert_eq!(columns, [3, 8]);
    answering.join().unwrap();
}

#[test]
fn saving_does_not_wait_for_a_starting_server() {
    let fixture = Fixture::new();
    fixture.server.update_documents(vec![fixture.open("a.rs", "a")]);
    let _peer = fixture.peer();
    let path = fixture.folder.path().join("a.rs");
    let request = FormattingRequest { path, tab_size: 4, uses_spaces: true, waits_for_server: false };
    assert!(question(|reply| fixture.server.format(request, reply)).unwrap_err().contains("still starting"));
}

#[test]
fn code_actions_know_the_problems_and_are_completed_when_chosen() {
    let fixture = Fixture::new();
    fixture.server.update_documents(vec![fixture.open("a.rs", "a bc")]);
    let mut peer = fixture.peer();
    peer.initialize(json!({"codeActionProvider": {"resolveProvider": true}}));
    peer.expect("textDocument/didOpen");
    let path = fixture.folder.path().join("a.rs");
    let uri = uri_of(&path).unwrap();
    let range = |start: usize, end: usize| {
        json!({"start": {"line": 0, "character": start}, "end": {"line": 0, "character": end}})
    };
    let near = json!({"range": range(2, 4), "message": "near", "severity": 4, "data": {"id": 7}});
    let far = json!({"range": range(0, 1), "message": "far"});
    let report = json!({"uri": uri, "diagnostics": [near, far]});
    peer.send(json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": report}));
    // The answer shows that the report has arrived as well.
    peer.send(json!({"jsonrpc": "2.0", "id": 1, "method": "workspace/workspaceFolders"}));
    peer.receive();

    let offered = json!({"title": "Fix", "kind": "quickfix", "data": 5});
    let completed_uri = uri.to_string();
    let answering = thread::spawn(move || {
        let request = peer.expect("textDocument/codeAction");
        assert_eq!(request["params"]["range"], range(2, 2));
        assert_eq!(request["params"]["context"]["diagnostics"], json!([near]));
        peer.answer(&request, json!([offered]));
        let request = peer.expect("codeAction/resolve");
        assert_eq!(request["params"], offered);
        let mut changes = serde_json::Map::new();
        changes.insert(completed_uri, json!([{"range": range(2, 4), "newText": "d"}]));
        let mut completed = offered;
        completed["edit"] = json!({"changes": changes});
        peer.answer(&request, completed);
        peer
    });
    let at = TextPosition { line: 0, column: 2 };
    let request = CodeActionRequest { path: path.clone(), start: at, end: at };
    let actions = question(|reply| fixture.server.find_code_actions(request, reply)).unwrap();
    let chosen = ServerHandle { path: path.clone(), handle: actions[0].handle.clone() };
    let steps = question(|reply| fixture.server.resolve_code_action(chosen, reply)).unwrap();
    assert_eq!((steps.files[0].path.clone(), steps.files[0].edits[0].text.as_str()), (path.clone(), "d"));
    assert_eq!(steps.command, None);
    let _peer = answering.join().unwrap();
    let command = ServerHandle { path, handle: json!({"title": "Run", "command": "editor.action.x"}) };
    assert!(question(|reply| fixture.server.run_command(command, reply)).is_err());
}

#[test]
fn servers_only_change_files_during_a_command() {
    let fixture = Fixture::new();
    let (sender, proposals) = unbounded();
    fixture.server.propose_edits_to(Arc::new(move |proposal: EditProposal| sender.send(proposal).unwrap()));
    fixture.server.update_documents(vec![fixture.open("a.rs", "abc")]);
    let mut peer = fixture.peer();
    peer.initialize(json!({"executeCommandProvider": {"commands": ["tidy"]}}));
    peer.expect("textDocument/didOpen");
    let path = fixture.folder.path().join("a.rs");
    let mut changes = serde_json::Map::new();
    let range = json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}});
    changes.insert(uri_of(&path).unwrap().to_string(), json!([{"range": range, "newText": "x"}]));
    let apply = json!({"jsonrpc": "2.0", "id": 9, "method": "workspace/applyEdit", "params": {"edit": {"changes": changes}}});

    peer.send(apply.clone());
    assert_eq!(peer.receive()["result"]["applied"], json!(false));
    let answering = thread::spawn(move || {
        let request = peer.expect("workspace/executeCommand");
        assert_eq!(request["params"], json!({"command": "tidy", "arguments": [1]}));
        for is_applied in [true, false] {
            peer.send(apply.clone());
            let answer = peer.receive();
            assert_eq!((&answer["id"], &answer["result"]["applied"]), (&json!(9), &json!(is_applied)));
        }
        peer.answer(&request, Value::Null);
        peer
    });
    let deciding = thread::spawn(move || {
        for decision in [Ok(()), Err("changed".to_owned())] {
            let proposal = proposals.recv_timeout(TIMEOUT).unwrap();
            assert_eq!(proposal.files[0].edits[0].text, "x");
            proposal.reply.send(decision);
        }
    });
    let command = ServerHandle { path, handle: json!({"title": "Tidy", "command": "tidy", "arguments": [1]}) };
    assert_eq!(question(|reply| fixture.server.run_command(command, reply)), Ok(()));
    answering.join().unwrap();
    deciding.join().unwrap();
}
