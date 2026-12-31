use std::path::PathBuf;

use super::reply::{Pending, Reply};
use super::text::{TextEdit, TextPosition};

#[derive(Clone, Debug)]
pub struct RenameRequest {
    pub path: PathBuf,
    /// Somewhere in the name to change.
    pub position: TextPosition,
    pub new_name: String,
}

#[derive(Clone, Debug)]
pub struct FileEdits {
    pub path: PathBuf,
    pub edits: Vec<TextEdit>,
}

/// The changes in all files, or a message that explains why the name cannot be changed.
pub type RenameAnswer = Result<Vec<FileEdits>, String>;
pub type RenameReply = Reply<Vec<FileEdits>>;
pub type PendingRename = Pending<Vec<FileEdits>>;
