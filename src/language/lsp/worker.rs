use std::collections::HashMap;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;

use crossbeam_channel::{Receiver, Sender};
use ropey::Rope;
use serde_json::{Value, json};

use super::ServerConfig;
use super::documents::{SyncedDocuments, uri_of};
use super::edits::read_workspace_edit;
use super::messages::{read_message, write_message};
use super::positions::PositionConverter;
use super::semantic_tokens::{self, TokenLegend};
use crate::language::OpenDocument;
use crate::language::rename::{RenameReply, RenameRequest};
use crate::language::tokens::{DocumentTokens, TokenReceiver};
use crate::process::launcher::{Launch, RunningProcess};

const METHOD_NOT_FOUND: i64 = -32601;
const FILE_CHANGED: u8 = 2;
const FILE_DELETED: u8 = 3;

pub enum Event {
    Documents(Vec<OpenDocument>),
    FilesChanged(Vec<PathBuf>),
    Rename(RenameRequest, RenameReply),
    SendTokensTo(TokenReceiver),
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
    root: Option<PathBuf>,
    launch: Launch,
    events: Sender<Event>,
    documents: Vec<OpenDocument>,
    token_receiver: Option<TokenReceiver>,
    connection: Option<Connection>,
    last_connection: ConnectionId,
    /// Keeps a broken server from being started again with every key press.
    has_failed: bool,
}

struct Connection {
    /// Closed when stopping, which is how servers without other means notice it.
    input: Option<Box<dyn Write + Send>>,
    process: Option<RunningProcess>,
    last_id: i64,
    pending: HashMap<i64, PendingAnswer>,
    /// Renames from before the server was ready.
    waiting: Vec<(RenameRequest, RenameReply)>,
    is_ready: bool,
    can_rename: bool,
    /// Only for servers that classify tokens.
    token_legend: Option<TokenLegend>,
    /// Some servers tell when they are still loading a project and can only guess.
    is_loading_project: bool,
    documents: SyncedDocuments,
}

enum PendingAnswer {
    Initialize,
    Rename(RenameReply),
    Tokens { path: PathBuf, text: Rope },
}

impl Worker {
    pub fn new(config: ServerConfig, root: Option<PathBuf>, launch: Launch, events: Sender<Event>) -> Self {
        Self {
            config,
            root,
            launch,
            events,
            documents: Vec::new(),
            token_receiver: None,
            connection: None,
            last_connection: 0,
            has_failed: false,
        }
    }

    pub fn run(mut self, events: &Receiver<Event>) {
        for event in events {
            match event {
                Event::Documents(documents) => self.update_documents(documents),
                Event::FilesChanged(paths) => self.report_changed_files(&paths),
                Event::Rename(request, reply) => self.rename(request, reply),
                Event::SendTokensTo(receiver) => {
                    self.token_receiver = Some(receiver);
                    self.request_tokens();
                }
                Event::FromServer(connection, _) if connection != self.last_connection => {}
                Event::FromServer(_, ServerEvent::Message(message)) => self.handle_message(message),
                Event::FromServer(_, ServerEvent::Disconnected) => self.handle_disconnect(),
                Event::Stop => break,
            }
        }
        if let Some(connection) = self.connection {
            connection.stop();
        }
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
        self.request_tokens();
    }

    /// Asks about all documents, because a change in one can give names in others a new meaning.
    fn request_tokens(&mut self) {
        if self.token_receiver.is_some()
            && let Some(connection) = &mut self.connection
        {
            connection.request_tokens();
        }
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

    fn rename(&mut self, request: RenameRequest, reply: RenameReply) {
        if self.connection.is_none()
            && let Err(error) = self.connect()
        {
            reply.send(Err(error));
            return;
        }
        if let Some(connection) = &mut self.connection {
            connection.rename(request, reply);
        }
    }

    fn connect(&mut self) -> Result<(), String> {
        let launched = (self.launch)().inspect_err(|_| self.has_failed = true)?;
        self.has_failed = false;
        self.last_connection += 1;
        let (id, events) = (self.last_connection, self.events.clone());
        thread::spawn(move || forward_messages(launched.output, id, &events));
        let mut connection = Connection {
            input: Some(launched.input),
            process: launched.process,
            last_id: 0,
            pending: HashMap::new(),
            waiting: Vec::new(),
            is_ready: false,
            can_rename: false,
            token_legend: None,
            is_loading_project: false,
            documents: SyncedDocuments::default(),
        };
        connection.request("initialize", self.initialize_parameters(), PendingAnswer::Initialize);
        self.connection = Some(connection);
        Ok(())
    }

    fn initialize_parameters(&self) -> Value {
        let mut parameters = json!({
            "processId": std::process::id(),
            "clientInfo": {"name": "HermuxCode", "version": env!("CARGO_PKG_VERSION")},
            "rootUri": self.root.as_deref().and_then(|root| uri_of(root).ok()),
            "workspaceFolders": self.workspace_folders(),
            "capabilities": {
                "general": {"positionEncodings": ["utf-16"]},
                "workspace": {
                    "configuration": true,
                    "workspaceFolders": true,
                    "workspaceEdit": {"documentChanges": true},
                    "semanticTokens": {"refreshSupport": true},
                },
                "textDocument": {
                    "synchronization": {},
                    "rename": {},
                    "semanticTokens": semantic_tokens::client_capabilities(),
                },
                "experimental": {"serverStatusNotification": true},
            },
        });
        if !self.config.initialization_options.is_null() {
            parameters["initializationOptions"] = self.config.initialization_options.clone();
        }
        parameters
    }

    fn workspace_folders(&self) -> Value {
        let folder = self.root.as_deref().and_then(|root| {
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
            (Some(_), None) => {}
            (None, id) => {
                let pending = id
                    .and_then(|id| id.as_i64())
                    .and_then(|id| self.connection.as_mut()?.pending.remove(&id));
                let result = match message.get("error") {
                    Some(error) => Err(error["message"].as_str().unwrap_or("The language server failed.").to_owned()),
                    None => Ok(message["result"].take()),
                };
                match pending {
                    Some(PendingAnswer::Initialize) => self.finish_connecting(result),
                    Some(PendingAnswer::Rename(reply)) => {
                        if let Some(connection) = &self.connection {
                            reply.send(result.and_then(|edit| read_workspace_edit(edit, &connection.documents)));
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

    fn follow_loading(&mut self, status: &Value) {
        if let Some(connection) = &mut self.connection {
            connection.is_loading_project = status["quiescent"] == Value::Bool(false);
        }
        self.request_tokens();
    }

    fn deliver_tokens(&self, path: PathBuf, text: Rope, answer: &Value) {
        if let Some(connection) = self.connection.as_ref().filter(|connection| !connection.is_loading_project)
            && let (Some(legend), Some(receive)) = (&connection.token_legend, &self.token_receiver)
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
        let rename_provider = &answer["capabilities"]["renameProvider"];
        connection.can_rename = rename_provider.is_object() || rename_provider == &Value::Bool(true);
        connection.token_legend = TokenLegend::read(&answer["capabilities"], &self.config.token_kinds);
        connection.is_ready = true;
        connection.notify("initialized", json!({}));
        if !self.config.settings.is_null() {
            let settings = json!({"settings": self.config.settings});
            connection.notify("workspace/didChangeConfiguration", settings);
        }
        self.sync_documents();
        if let Some(connection) = &mut self.connection {
            for (request, reply) in std::mem::take(&mut connection.waiting) {
                connection.rename(request, reply);
            }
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
            "workspace/applyEdit" => Some(json!({"applied": false})),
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
        let pending = connection.pending.drain().filter_map(|(_, pending)| match pending {
            PendingAnswer::Rename(reply) => Some(reply),
            PendingAnswer::Initialize | PendingAnswer::Tokens { .. } => None,
        });
        let waiting = connection.waiting.drain(..).map(|(_, reply)| reply);
        for reply in pending.chain(waiting) {
            reply.send(Err(reason.to_owned()));
        }
        connection.stop();
    }
}

impl Connection {
    fn rename(&mut self, request: RenameRequest, reply: RenameReply) {
        if !self.is_ready {
            self.waiting.push((request, reply));
            return;
        }
        if !self.can_rename {
            reply.send(Err("This language server cannot rename.".to_owned()));
            return;
        }
        let position = self
            .documents
            .text(&request.path)
            .and_then(|text| PositionConverter::new(text).to_lsp(request.position));
        let (Some(position), Some(uri)) = (position, self.documents.uri(&request.path)) else {
            reply.send(Err("The language server does not know this file.".to_owned()));
            return;
        };
        let parameters = json!({
            "textDocument": {"uri": uri},
            "position": position,
            "newName": request.new_name,
        });
        self.request("textDocument/rename", parameters, PendingAnswer::Rename(reply));
    }

    fn request_tokens(&mut self) {
        if !self.is_ready || self.is_loading_project || self.token_legend.is_none() {
            return;
        }
        let documents: Vec<_> = self
            .documents
            .iter()
            .map(|(path, uri, text)| (json!({"textDocument": {"uri": uri}}), path.to_path_buf(), text.clone()))
            .collect();
        for (parameters, path, text) in documents {
            self.request("textDocument/semanticTokens/full", parameters, PendingAnswer::Tokens { path, text });
        }
    }

    fn request(&mut self, method: &str, parameters: Value, pending: PendingAnswer) {
        self.last_id += 1;
        self.pending.insert(self.last_id, pending);
        let mut message = json!({"jsonrpc": "2.0", "id": self.last_id, "method": method});
        if !parameters.is_null() {
            message["params"] = parameters;
        }
        self.write(&message);
    }

    fn notify(&mut self, method: &str, parameters: Value) {
        let mut message = json!({"jsonrpc": "2.0", "method": method});
        if !parameters.is_null() {
            message["params"] = parameters;
        }
        self.write(&message);
    }

    fn write(&mut self, message: &Value) {
        if let Some(input) = &mut self.input {
            // A server that no longer reads has ended, which the reading thread reports.
            let _ = write_message(input, message);
        }
    }

    fn stop(mut self) {
        let id = self.last_id + 1;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": "shutdown"}));
        self.notify("exit", Value::Null);
        self.input = None;
        if let Some(mut process) = self.process.take() {
            thread::spawn(move || process.wait_or_kill());
        }
    }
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
