use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::thread;

use ropey::Rope;
use serde_json::{Value, json};

use super::abilities::Abilities;
use super::documents::SyncedDocuments;
use super::messages::write_message;
use super::progress::Progress;
use super::questions::{AskedQuestion, Question};
use crate::editor::text_encoding::TextEncoding;
use crate::language::reply::Pending;
use crate::process::launcher::RunningProcess;

/// A running server and what it still owes an answer to.
pub struct Connection {
    /// Closed when stopping, which is how servers without other means notice it.
    input: Option<Box<dyn Write + Send>>,
    pub process: Option<RunningProcess>,
    last_id: i64,
    pub pending: HashMap<i64, PendingAnswer>,
    /// Questions from before the server was ready.
    pub waiting: Vec<Question>,
    pub is_ready: bool,
    pub abilities: Abilities,
    /// Some servers tell when they are still loading a project and can only guess.
    pub is_loading_project: bool,
    pub progress: Progress,
    pub documents: SyncedDocuments,
    /// Requests of the server whose edits wait for a decision.
    pub proposed_edits: Vec<(Value, Pending<()>)>,
}

pub enum PendingAnswer {
    Initialize,
    Question(AskedQuestion),
    Tokens { path: PathBuf, text: Rope },
}

impl Connection {
    pub fn new(
        input: Box<dyn Write + Send>,
        process: Option<RunningProcess>,
        fallback_encoding: TextEncoding,
    ) -> Self {
        Self {
            input: Some(input),
            process,
            last_id: 0,
            pending: HashMap::new(),
            waiting: Vec::new(),
            is_ready: false,
            abilities: Abilities::default(),
            is_loading_project: false,
            progress: Progress::default(),
            documents: SyncedDocuments::new(fallback_encoding),
            proposed_edits: Vec::new(),
        }
    }

    pub fn ask(&mut self, question: Question) {
        if !self.is_ready {
            if question.is_worth_waiting() {
                self.waiting.push(question);
            } else {
                question.refuse("The language server is still starting.");
            }
            return;
        }
        self.send_question(question, 1);
    }

    pub fn ask_again(&mut self, asked: AskedQuestion) {
        let attempts = asked.attempts() + 1;
        match asked.into_repeated(&self.documents) {
            Ok(question) => self.send_question(question, attempts),
            Err(asked) => asked.refuse("The code has changed meanwhile."),
        }
    }

    fn send_question(&mut self, question: Question, attempts: usize) {
        let Some(question) = question.answer_from_known(&self.abilities, &self.documents) else {
            return;
        };
        if let Some(obstacle) = question.obstacle(&self.abilities) {
            question.refuse(obstacle);
            return;
        }
        let Some(parameters) = question.parameters(&self.documents) else {
            question.refuse("The language server does not know this file.");
            return;
        };
        let method = question.method();
        let asked = question.into_asked(&self.documents, attempts);
        self.request(method, parameters, PendingAnswer::Question(asked));
    }

    /// What the server does at the moment apart from answering.
    pub fn activity(&self) -> Option<String> {
        if !self.is_ready {
            return Some("Starting…".to_owned());
        }
        self.progress.description().or_else(|| self.is_loading_project.then(|| "Loading Project…".to_owned()))
    }

    pub fn request_tokens(&mut self) {
        if !self.is_ready || self.is_loading_project || self.abilities.token_legend.is_none() {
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

    pub fn request(&mut self, method: &str, parameters: Value, pending: PendingAnswer) {
        self.last_id += 1;
        self.pending.insert(self.last_id, pending);
        let mut message = json!({"jsonrpc": "2.0", "id": self.last_id, "method": method});
        if !parameters.is_null() {
            message["params"] = parameters;
        }
        self.write(&message);
    }

    pub fn notify(&mut self, method: &str, parameters: Value) {
        let mut message = json!({"jsonrpc": "2.0", "method": method});
        if !parameters.is_null() {
            message["params"] = parameters;
        }
        self.write(&message);
    }

    pub fn write(&mut self, message: &Value) {
        if let Some(input) = &mut self.input {
            // A server that no longer reads has ended, which the reading thread reports.
            let _ = write_message(input, message);
        }
    }

    pub fn is_running_command(&self) -> bool {
        self.pending.values().any(|pending| matches!(pending, PendingAnswer::Question(asked) if asked.is_command()))
    }

    /// Tells the server which of the proposed edits have been made.
    pub fn report_decided_edits(&mut self) {
        for (id, pending) in std::mem::take(&mut self.proposed_edits) {
            match pending.poll() {
                Some(decision) => self.answer(&id, edit_result(decision)),
                None => self.proposed_edits.push((id, pending)),
            }
        }
    }

    pub fn answer(&mut self, id: &Value, result: Value) {
        self.write(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    pub fn stop(mut self) {
        let id = self.last_id + 1;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": "shutdown"}));
        self.notify("exit", Value::Null);
        self.input = None;
        if let Some(mut process) = self.process.take() {
            thread::spawn(move || process.wait_or_kill());
        }
    }
}

pub fn edit_result(decision: Result<(), String>) -> Value {
    match decision {
        Ok(()) => json!({"applied": true}),
        Err(reason) => json!({"applied": false, "failureReason": reason}),
    }
}
