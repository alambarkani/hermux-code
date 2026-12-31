//! Changes that a language server offers for a place in the code, such as fixing a mistake.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use super::reply::Reply;
use super::text::{FileEdits, TextPosition};

/// Asks for what can be done with a part of an open document.
#[derive(Clone, Debug)]
pub struct CodeActionRequest {
    pub path: PathBuf,
    pub start: TextPosition,
    pub end: TextPosition,
}

/// The most useful comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CodeActionKind {
    QuickFix,
    Refactoring,
    /// Concerns the whole file, such as sorting its imports.
    WholeFile,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CodeAction {
    pub title: String,
    pub kind: CodeActionKind,
    /// The server considers it the obvious choice.
    pub is_preferred: bool,
    /// How the server recognizes it.
    pub handle: Value,
}

/// Something of the server that belongs to an open document.
#[derive(Clone, Debug)]
pub struct ServerHandle {
    pub path: PathBuf,
    pub handle: Value,
}

/// What a code action does: first the edits, then the command.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeActionSteps {
    pub files: Vec<FileEdits>,
    /// Runs in the server, which may propose further edits meanwhile.
    pub command: Option<Value>,
}

/// Edits that a command of the server wants to make. It waits for the reply.
pub struct EditProposal {
    pub files: Vec<FileEdits>,
    pub reply: Reply<()>,
}

pub type EditProposalReceiver = Arc<dyn Fn(EditProposal) + Send + Sync>;
