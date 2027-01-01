use std::sync::Mutex;

use ropey::Rope;
use serde_json::json;

use super::super::LanguageServers;
use super::super::suggestions::{Suggestion, SuggestionKind};
use super::super::text::TextPosition;
use super::*;

/// Answers with what the test has given it, and keeps questions that it has no answer for.
struct FakeServer {
    name: &'static str,
    triggers: Vec<char>,
    suggestions: Option<Result<Suggestions, String>>,
    explanation: Result<Option<String>, String>,
    unanswered: Mutex<Vec<Reply<Suggestions>>>,
    documents: Mutex<Vec<OpenDocument>>,
}

impl FakeServer {
    fn new(name: &'static str, labels: &[&str]) -> Self {
        Self {
            name,
            triggers: Vec::new(),
            suggestions: Some(Ok(suggestions(labels))),
            explanation: Ok(Some(name.to_owned())),
            unanswered: Mutex::default(),
            documents: Mutex::default(),
        }
    }
}

impl LanguageServer for FakeServer {
    fn supports(&self, language: &str) -> bool {
        language == "C#"
    }

    fn update_documents(&self, documents: Vec<OpenDocument>) {
        *self.documents.lock().unwrap() = documents;
    }

    fn files_changed(&self, _paths: &[PathBuf]) {}

    fn rename(&self, _request: RenameRequest, reply: RenameReply) {
        reply.send(Err(self.name.to_owned()));
    }

    fn typing_triggers(&self) -> TypingTriggers {
        TypingTriggers { suggestions: self.triggers.clone(), parameters: Vec::new() }
    }

    fn suggest(&self, _request: SuggestionRequest, reply: Reply<Suggestions>) {
        match &self.suggestions {
            Some(answer) => reply.send(answer.clone()),
            None => self.unanswered.lock().unwrap().push(reply),
        }
    }

    fn describe_suggestion(&self, request: DetailsRequest, reply: Reply<SuggestionDetails>) {
        let documentation = format!("{} {}", self.name, request.handle);
        reply.send(Ok(SuggestionDetails { documentation, extra_edits: Vec::new() }));
    }

    fn explain(&self, _at: CodePosition, reply: Reply<Option<String>>) {
        reply.send(self.explanation.clone());
    }
}

fn suggestions(labels: &[&str]) -> Suggestions {
    let items = labels.iter().map(|label| Suggestion {
        label: (*label).to_owned(),
        origin: String::new(),
        signature: String::new(),
        kind: SuggestionKind::Method,
        filter_text: (*label).to_owned(),
        sort_text: (*label).to_owned(),
        inserted: (*label).to_owned(),
        is_snippet: false,
        replaced: None,
        details: SuggestionDetails::default(),
        handle: Some(json!(label)),
    });
    Suggestions { text: Rope::new(), items: items.collect(), is_complete: true }
}

fn place() -> CodePosition {
    CodePosition { path: "a.cs".into(), position: TextPosition { line: 0, column: 0 } }
}

fn combined(main: Option<FakeServer>, supplement: FakeServer) -> Arc<dyn LanguageServer> {
    let mut servers = LanguageServers::default();
    if let Some(main) = main {
        servers.register(Arc::new(main));
    }
    servers.register_supplement(Arc::new(supplement));
    servers.for_language("C#").unwrap()
}

fn suggest(server: &dyn LanguageServer, trigger: Option<char>) -> Result<Suggestions, String> {
    let (reply, pending) = Pending::new(|| {});
    server.suggest(SuggestionRequest { at: place(), trigger }, reply);
    pending.wait()
}

fn labels(suggestions: &Suggestions) -> Vec<&str> {
    suggestions.items.iter().map(|suggestion| suggestion.label.as_str()).collect()
}

fn explain(server: &dyn LanguageServer) -> Result<Option<String>, String> {
    let (reply, pending) = Pending::new(|| {});
    server.explain(place(), reply);
    pending.wait()
}

#[test]
fn suggestions_are_joined_and_described_by_the_server_that_made_them() {
    let server = combined(Some(FakeServer::new("main", &["a"])), FakeServer::new("unity", &["Awake"]));
    let answer = suggest(&*server, None).unwrap();
    assert_eq!(labels(&answer), ["a", "Awake"]);
    assert!(answer.is_complete);
    let descriptions = answer.items.into_iter().map(|suggestion| {
        let (reply, pending) = Pending::new(|| {});
        server.describe_suggestion(DetailsRequest { path: "a.cs".into(), handle: suggestion.handle.unwrap() }, reply);
        pending.wait().unwrap().documentation
    });
    assert_eq!(descriptions.collect::<Vec<_>>(), ["main \"a\"", "unity \"Awake\""]);
}

#[test]
fn only_servers_that_know_a_trigger_are_asked_after_it() {
    let main = FakeServer { triggers: vec!['.'], ..FakeServer::new("main", &["a"]) };
    let server = combined(Some(main), FakeServer::new("unity", &["Awake"]));
    assert_eq!(server.typing_triggers().suggestions, ['.']);
    assert_eq!(labels(&suggest(&*server, Some('.')).unwrap()), ["a"]);
}

#[test]
fn a_busy_or_failing_main_server_does_not_hold_back_what_others_know() {
    let busy = FakeServer { suggestions: None, ..FakeServer::new("main", &[]) };
    let failing = FakeServer { suggestions: Some(Err("broken".to_owned())), ..FakeServer::new("main", &[]) };
    for main in [Some(busy), Some(failing), None] {
        let answer = suggest(&*combined(main, FakeServer::new("unity", &["Awake"])), None).unwrap();
        assert_eq!(labels(&answer), ["Awake"]);
        assert!(!answer.is_complete);
    }
}

#[test]
fn supplements_without_suggestions_change_nothing() {
    let failing = FakeServer { suggestions: Some(Err("broken".to_owned())), ..FakeServer::new("main", &[]) };
    assert_eq!(suggest(&*combined(Some(failing), FakeServer::new("unity", &[])), None).unwrap_err(), "broken");
    let broken = FakeServer { suggestions: Some(Err("broken".to_owned())), ..FakeServer::new("unity", &[]) };
    let answer = suggest(&*combined(Some(FakeServer::new("main", &["a"])), broken), None).unwrap();
    assert_eq!((labels(&answer), answer.is_complete), (vec!["a"], true));
}

#[test]
fn explanations_are_joined() {
    let explained = |main, supplement| {
        let main = FakeServer { explanation: main, ..FakeServer::new("main", &[]) };
        let supplement = FakeServer { explanation: supplement, ..FakeServer::new("unity", &[]) };
        explain(&*combined(Some(main), supplement))
    };
    let text = |text: &str| Ok(Some(text.to_owned()));
    assert_eq!(explained(text("a"), text("b")), text("a\n\n---\n\nb"));
    assert_eq!(explained(Ok(None), text("b")), text("b"));
    assert_eq!(explained(Err("broken".to_owned()), text("b")), text("b"));
    assert_eq!(explained(text("a"), Ok(None)), text("a"));
    assert_eq!(explained(Ok(None), Ok(None)), Ok(None));
    assert_eq!(explained(Err("broken".to_owned()), Ok(None)), Err("broken".to_owned()));
}

#[test]
fn the_main_server_is_responsible_and_supplements_know_the_documents() {
    let mut servers = LanguageServers::default();
    let (supplement, main) = (Arc::new(FakeServer::new("unity", &[])), Arc::new(FakeServer::new("main", &[])));
    servers.register_supplement(supplement.clone());
    servers.register(main.clone());
    servers.register(Arc::new(FakeServer::new("second", &[])));
    let document = |language: &str| OpenDocument { path: "a".into(), language: language.to_owned(), text: Rope::new() };
    servers.update_documents(&[document("C#"), document("Rust")]);
    assert_eq!(supplement.documents.lock().unwrap().len(), 1);
    assert_eq!(main.documents.lock().unwrap().len(), 1);
    let (reply, pending) = Pending::new(|| {});
    let position = place().position;
    let request = RenameRequest { path: "a".into(), position, new_name: "b".to_owned() };
    servers.for_language("C#").unwrap().rename(request, reply);
    assert_eq!(pending.wait().unwrap_err(), "main");
}
