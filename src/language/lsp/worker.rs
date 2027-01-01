use std::collections::HashSet;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use ropey::Rope;
use serde_json::{Value, json};

use super::{ServerConfig, Workspace};
use super::abilities::{Abilities, client_capabilities};
use super::connection::{Connection, PendingAnswer, edit_result};
use super::documents::{path_of, uri_of};
use super::edits::read_workspace_edit;
use super::messages::read_message;
use super::problems::read_problems;
use super::questions::Question;
use crate::language::OpenDocument;
use crate::language::activity::{Activity, ActivityReceiver};
use crate::language::code_actions::{EditProposal, EditProposalReceiver};
use crate::language::problems::{FileProblems, ProblemReceiver};
use crate::language::reply::Pending;
use crate::language::suggestions::TypingTriggers;
use crate::language::tokens::{DocumentTokens, TokenReceiver};
use crate::process::launcher::{Launch, RunningProcess};

/// Classifying all documents after every key press would keep the server from more urgent answers.
const TOKEN_DELAY: Duration = Duration::from_millis(150);
/// The codes for "content modified" and "server cancelled". The question itself was fine.
const INTERRUPTIONS: [i64; 2] = [-32801, -32802];
const METHOD_NOT_FOUND: i64 = -32601;
const FILE_CHANGED: u8 = 2;
const FILE_DELETED: u8 = 3;

pub enum Event {
    Documents(Vec<OpenDocument>),
    FilesChanged(Vec<PathBuf>),
    Ask(Question),
    SendTokensTo(TokenReceiver),
    SendProblemsTo(ProblemReceiver),
    ProposeEditsTo(EditProposalReceiver),
    ReportActivityTo(ActivityReceiver),
    /// The interface has made or refused edits that the server had proposed.
    EditsDecided(ConnectionId),
    Saved(PathBuf),
    FromServer(ConnectionId, ServerEvent),
    Stop,
}

/// Tells events of the current connection from late ones of an earlier connection.
type ConnectionId = u64;

pub enum ServerEvent {
    Message(Value),
    /// The server has ended or sent something unreadable.
    Disconnected,
}

/// Owns the connection to one server on a thread of its own.
pub struct Worker {
    config: ServerConfig,
    workspace: Workspace,
    launch: Launch,
    events: Sender<Event>,
    documents: Vec<OpenDocument>,
    token_receiver: Option<TokenReceiver>,
    problem_receiver: Option<ProblemReceiver>,
    edit_receiver: Option<EditProposalReceiver>,
    activity_receiver: Option<ActivityReceiver>,
    reported_activity: Activity,
    /// Files whose problems would stay forever if the server stopped.
    files_with_problems: HashSet<PathBuf>,
    tokens_due: Option<Instant>,
    /// Where the interface looks them up without waiting for this thread.
    typing_triggers: Arc<Mutex<TypingTriggers>>,
    connection: Option<Connection>,
    last_connection: ConnectionId,
    /// Keeps a broken server from being started again with every key press.
    has_failed: bool,
}

impl Worker {
    pub fn new(
        config: ServerConfig,
        workspace: Workspace,
        launch: Launch,
        events: Sender<Event>,
        typing_triggers: Arc<Mutex<TypingTriggers>>,
    ) -> Self {
        Self {
            config,
            workspace,
            launch,
            events,
            documents: Vec::new(),
            token_receiver: None,
            problem_receiver: None,
            edit_receiver: None,
            activity_receiver: None,
            reported_activity: None,
            files_with_problems: HashSet::new(),
            tokens_due: None,
            typing_triggers,
            connection: None,
            last_connection: 0,
            has_failed: false,
        }
    }

    pub fn run(mut self, events: &Receiver<Event>) {
        while let Some(event) = self.next_event(events) {
            match event {
                Event::Documents(documents) => self.update_documents(documents),
                Event::FilesChanged(paths) => self.report_changed_files(&paths),
                Event::Ask(question) => self.ask(question),
                Event::SendTokensTo(receiver) => {
                    self.token_receiver = Some(receiver);
                    self.request_tokens();
                }
                Event::SendProblemsTo(receiver) => self.problem_receiver = Some(receiver),
                Event::ProposeEditsTo(receiver) => self.edit_receiver = Some(receiver),
                Event::ReportActivityTo(receiver) => self.activity_receiver = Some(receiver),
                Event::EditsDecided(id) => {
                    if let Some(connection) = self.connection.as_mut().filter(|_| id == self.last_connection) {
                        connection.report_decided_edits();
                    }
                }
                Event::Saved(path) => self.report_saved_file(&path),
                Event::FromServer(connection, _) if connection != self.last_connection => {}
                Event::FromServer(_, ServerEvent::Message(message)) => self.handle_message(message),
                Event::FromServer(_, ServerEvent::Disconnected) => self.handle_disconnect(),
                Event::Stop => break,
            }
            self.report_activity();
        }
        if let Some(connection) = self.connection {
            connection.stop();
        }
    }

    fn report_activity(&mut self) {
        let Some(receive) = &self.activity_receiver else {
            return;
        };
        let activity = self.connection.as_ref().and_then(Connection::activity);
        let activity = activity.map(|activity| format!("{}: {activity}", self.config.name));
        if activity != self.reported_activity {
            self.reported_activity.clone_from(&activity);
            receive(activity);
        }
    }

    /// Does what is due while nothing happens. `None` once nobody can send events any more.
    fn next_event(&mut self, events: &Receiver<Event>) -> Option<Event> {
        while let Some(due) = self.tokens_due {
            match events.recv_deadline(due) {
                Ok(event) => return Some(event),
                Err(RecvTimeoutError::Timeout) => {
                    self.tokens_due = None;
                    self.request_tokens();
                }
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
        events.recv().ok()
    }

    fn update_documents(&mut self, documents: Vec<OpenDocument>) {
        self.documents = documents;
        if self.connection.is_none() && !self.documents.is_empty() && !self.has_failed {
            // Problems are reported once the server is needed for something.
            let _ = self.connect();
        }
        self.sync_documents();
    }

    fn sync_documents(&mut self) {
        if let Some(connection) = self.connection.as_mut().filter(|connection| connection.is_ready) {
            for notification in connection.documents.update(&self.documents, &self.config.languages) {
                connection.notify(notification.method, notification.parameters);
            }
        }
        self.tokens_due = Some(Instant::now() + TOKEN_DELAY);
    }

    /// Asks about all documents, because a change in one can give names in others a new meaning.
    fn request_tokens(&mut self) {
        if self.token_receiver.is_some()
            && let Some(connection) = &mut self.connection
        {
            connection.request_tokens();
        }
    }

    fn report_saved_file(&mut self, path: &Path) {
        if let Some(connection) = self.connection.as_mut().filter(|connection| connection.abilities.follows_saving)
            && let Some(uri) = connection.documents.uri(path)
        {
            let parameters = json!({"textDocument": {"uri": uri}});
            connection.notify("textDocument/didSave", parameters);
        }
    }

    fn deliver_problems(&mut self, report: &Value) {
        let path = report["uri"].as_str().and_then(|uri| path_of(&uri.parse().ok()?));
        let (Some(path), Some(connection)) = (path, &mut self.connection) else {
            return;
        };
        let diagnostics = &report["diagnostics"];
        connection.documents.set_diagnostics(path.clone(), diagnostics.as_array().cloned().unwrap_or_default());
        let Some(receive) = &self.problem_receiver else {
            return;
        };
        let problems = connection.documents.text_or_file(&path).map(|text| {
            let problems = read_problems(diagnostics, &text);
            FileProblems { path: path.clone(), text, problems }
        });
        // Files that are gone have no problems any more.
        let problems = problems.unwrap_or_else(|_| no_problems(path.clone()));
        if problems.problems.is_empty() {
            // Servers also report the many files in which they find nothing.
            if !self.files_with_problems.remove(&path) {
                return;
            }
        } else {
            self.files_with_problems.insert(path);
        }
        receive(problems);
    }

    fn report_changed_files(&mut self, paths: &[PathBuf]) {
        let Some(connection) = self.connection.as_mut().filter(|connection| connection.is_ready) else {
            return;
        };
        let changes: Vec<Value> = paths
            .iter()
            .filter(|path| !is_inside_git_folder(path))
            .filter_map(|path| {
                let kind = if path.exists() { FILE_CHANGED } else { FILE_DELETED };
                Some(json!({"uri": uri_of(path).ok()?, "type": kind}))
            })
            .collect();
        if !changes.is_empty() {
            connection.notify("workspace/didChangeWatchedFiles", json!({"changes": changes}));
        }
    }

    /// Only starts the server for what was asked for explicitly, so that a broken one is not
    /// started again with every key press.
    fn ask(&mut self, question: Question) {
        if self.connection.is_none()
            && question.is_worth_waiting()
            && let Err(error) = self.connect()
        {
            question.refuse(&error);
            return;
        }
        match &mut self.connection {
            Some(connection) => connection.ask(question),
            None => question.refuse("The language server is not running."),
        }
    }

    fn connect(&mut self) -> Result<(), String> {
        let launched = (self.launch)().inspect_err(|_| self.has_failed = true)?;
        self.has_failed = false;
        self.last_connection += 1;
        let (id, events) = (self.last_connection, self.events.clone());
        thread::spawn(move || forward_messages(launched.output, id, &events));
        let mut connection = Connection::new(launched.input, launched.process, self.workspace.fallback_encoding);
        connection.request("initialize", self.initialize_parameters(), PendingAnswer::Initialize);
        self.connection = Some(connection);
        Ok(())
    }

    fn initialize_parameters(&self) -> Value {
        let mut parameters = json!({
            "processId": std::process::id(),
            "clientInfo": {"name": "HermuxCode", "version": env!("CARGO_PKG_VERSION")},
            "rootUri": self.workspace.root.as_deref().and_then(|root| uri_of(root).ok()),
            "workspaceFolders": self.workspace_folders(),
            "capabilities": client_capabilities(),
        });
        if !self.config.initialization_options.is_null() {
            parameters["initializationOptions"] = self.config.initialization_options.clone();
        }
        parameters
    }

    fn workspace_folders(&self) -> Value {
        let folder = self.workspace.root.as_deref().and_then(|root| {
            let name = root.file_name().unwrap_or(root.as_os_str()).to_string_lossy();
            Some(json!([{"uri": uri_of(root).ok()?, "name": name}]))
        });
        folder.unwrap_or(Value::Null)
    }

    fn handle_message(&mut self, mut message: Value) {
        let method = message["method"].as_str().map(str::to_owned);
        let id = message.get("id").filter(|id| !id.is_null()).cloned();
        match (method, id) {
            (Some(method), Some(id)) => self.answer_request(&method, &id, &message["params"]),
            (Some(method), None) if method == "experimental/serverStatus" => {
                self.follow_loading(&message["params"]);
            }
            (Some(method), None) if method == "$/progress" => {
                if let Some(connection) = &mut self.connection {
                    connection.progress.update(&message["params"]);
                }
            }
            (Some(method), None) if method == "textDocument/publishDiagnostics" => {
                self.deliver_problems(&message["params"]);
            }
            (Some(_), None) => {}
            (None, id) => {
                let pending = id
                    .and_then(|id| id.as_i64())
                    .and_then(|id| self.connection.as_mut()?.pending.remove(&id));
                let error_code = message["error"]["code"].as_i64();
                if error_code.is_some_and(|code| INTERRUPTIONS.contains(&code)) {
                    self.repeat_interrupted(pending);
                    return;
                }
                let result = match message.get("error") {
                    Some(error) => Err(error["message"].as_str().unwrap_or("The language server failed.").to_owned()),
                    None => Ok(message["result"].take()),
                };
                match pending {
                    Some(PendingAnswer::Initialize) => self.finish_connecting(result),
                    Some(PendingAnswer::Question(question)) => {
                        if let Some(connection) = &self.connection {
                            question.answer(result, &connection.documents);
                        }
                    }
                    Some(PendingAnswer::Tokens { path, text }) => {
                        // A failure is no loss, because the next change asks again.
                        if let Ok(answer) = result {
                            self.deliver_tokens(path, text, &answer);
                        }
                    }
                    None => {}
                }
            }
        }
    }

    /// Servers give up on a question when they learn something new about the project meanwhile.
    fn repeat_interrupted(&mut self, pending: Option<PendingAnswer>) {
        match pending {
            Some(PendingAnswer::Question(question)) => {
                if let Some(connection) = &mut self.connection {
                    connection.ask_again(question);
                }
            }
            Some(PendingAnswer::Tokens { .. }) => self.tokens_due = Some(Instant::now() + TOKEN_DELAY),
            Some(PendingAnswer::Initialize) => self.disconnect("The language server could not start."),
            None => {}
        }
    }

    fn follow_loading(&mut self, status: &Value) {
        if let Some(connection) = &mut self.connection {
            connection.is_loading_project = status["quiescent"] == Value::Bool(false);
        }
        self.request_tokens();
    }

    fn deliver_tokens(&self, path: PathBuf, text: Rope, answer: &Value) {
        if let Some(connection) = self.connection.as_ref().filter(|connection| !connection.is_loading_project)
            && let (Some(legend), Some(receive)) = (&connection.abilities.token_legend, &self.token_receiver)
        {
            let lines = legend.decode(answer, &text);
            receive(DocumentTokens { path, text, lines });
        }
    }

    fn finish_connecting(&mut self, result: Result<Value, String>) {
        let answer = match result {
            Ok(answer) => answer,
            Err(error) => {
                self.disconnect(&format!("The language server could not start: {error}"));
                return;
            }
        };
        let Some(connection) = &mut self.connection else {
            return;
        };
        let abilities = Abilities::read(&answer["capabilities"], &self.config.token_kinds);
        *self.typing_triggers.lock().unwrap_or_else(PoisonError::into_inner) = abilities.typing_triggers.clone();
        connection.abilities = abilities;
        connection.is_ready = true;
        connection.notify("initialized", json!({}));
        if !self.config.settings.is_null() {
            let settings = json!({"settings": self.config.settings});
            connection.notify("workspace/didChangeConfiguration", settings);
        }
        self.sync_documents();
        if let Some(connection) = &mut self.connection {
            for question in std::mem::take(&mut connection.waiting) {
                connection.ask(question);
            }
        }
    }

    /// Servers may only change files while they run a command that the user has asked for.
    fn propose_edits(&mut self, id: &Value, edit: Value) {
        let Some(connection) = &mut self.connection else {
            return;
        };
        let Some(receive) = self.edit_receiver.as_ref().filter(|_| connection.is_running_command()) else {
            connection.answer(id, edit_result(Err("Nobody has asked for changes.".to_owned())));
            return;
        };
        match read_workspace_edit(edit, &connection.documents) {
            Ok(files) => {
                let (events, connection_id) = (self.events.clone(), self.last_connection);
                let (reply, pending) = Pending::new(move || {
                    let _ = events.send(Event::EditsDecided(connection_id));
                });
                connection.proposed_edits.push((id.clone(), pending));
                receive(EditProposal { files, reply });
            }
            Err(error) => connection.answer(id, edit_result(Err(error))),
        }
    }

    fn answer_request(&mut self, method: &str, id: &Value, parameters: &Value) {
        let result = match method {
            "workspace/configuration" => {
                let items = parameters["items"].as_array().map_or(&[][..], Vec::as_slice);
                let section = |item: &Value| settings_section(&self.config.settings, item["section"].as_str());
                Some(items.iter().map(section).collect())
            }
            "workspace/workspaceFolders" => Some(self.workspace_folders()),
            "workspace/applyEdit" => {
                self.propose_edits(id, parameters["edit"].clone());
                return;
            }
            "client/registerCapability"
            | "client/unregisterCapability"
            | "window/showMessageRequest"
            | "window/workDoneProgress/create"
            | "workspace/semanticTokens/refresh" => Some(Value::Null),
            _ => None,
        };
        let answer = match result {
            Some(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            None => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": METHOD_NOT_FOUND, "message": format!("{method} is not supported")},
            }),
        };
        if let Some(connection) = &mut self.connection {
            connection.write(&answer);
        }
        if method == "workspace/semanticTokens/refresh" {
            self.request_tokens();
        }
    }

    fn handle_disconnect(&mut self) {
        let errors = self
            .connection
            .as_ref()
            .and_then(|connection| connection.process.as_ref())
            .map(RunningProcess::last_errors)
            .unwrap_or_default();
        self.disconnect(format!("The language server has stopped. {errors}").trim_end());
    }

    /// Reports a failure to everybody who waits. Only the next rename starts the server again.
    fn disconnect(&mut self, reason: &str) {
        let Some(mut connection) = self.connection.take() else {
            return;
        };
        self.has_failed = true;
        for path in self.files_with_problems.drain() {
            if let Some(receive) = &self.problem_receiver {
                receive(no_problems(path));
            }
        }
        for (_, pending) in connection.pending.drain() {
            if let PendingAnswer::Question(question) = pending {
                question.refuse(reason);
            }
        }
        for question in connection.waiting.drain(..) {
            question.refuse(reason);
        }
        connection.stop();
    }
}

fn no_problems(path: PathBuf) -> FileProblems {
    FileProblems { path, text: Rope::new(), problems: Vec::new() }
}

fn forward_messages(output: Box<dyn Read + Send>, id: ConnectionId, events: &Sender<Event>) {
    let mut output = BufReader::new(output);
    while let Ok(Some(message)) = read_message(&mut output) {
        if events.send(Event::FromServer(id, ServerEvent::Message(message))).is_err() {
            return;
        }
    }
    let _ = events.send(Event::FromServer(id, ServerEvent::Disconnected));
}

/// Servers ask for parts of their settings, for example `gopls` or `python.analysis`.
fn settings_section(settings: &Value, section: Option<&str>) -> Value {
    let parts = section.unwrap_or_default().split('.').filter(|part| !part.is_empty());
    let found = parts.into_iter().try_fold(settings, |settings, part| settings.get(part));
    found.cloned().unwrap_or(Value::Null)
}

fn is_inside_git_folder(path: &Path) -> bool {
    path.iter().any(|part| part == ".git")
}
