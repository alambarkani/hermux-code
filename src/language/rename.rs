use std::path::PathBuf;

use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded};
use ropey::Rope;

/// Both numbers start at zero, and columns count characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPosition {
    pub line: usize,
    pub column: usize,
}

/// The text of an open file, which may have unsaved changes.
#[derive(Clone, Debug)]
#[cfg_attr(not(test), expect(dead_code, reason = "only language servers read this"))]
pub struct OpenDocument {
    pub path: PathBuf,
    pub text: Rope,
}

#[derive(Clone, Debug)]
#[cfg_attr(not(test), expect(dead_code, reason = "only language servers read this"))]
pub struct RenameRequest {
    pub path: PathBuf,
    /// Somewhere in the name to change.
    pub position: TextPosition,
    pub new_name: String,
    pub open_documents: Vec<OpenDocument>,
}

#[derive(Clone, Debug)]
pub struct TextEdit {
    pub start: TextPosition,
    pub end: TextPosition,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct FileEdits {
    pub path: PathBuf,
    pub edits: Vec<TextEdit>,
}

/// The changes in all files, or a message that explains why the name cannot be changed.
pub type RenameAnswer = Result<Vec<FileEdits>, String>;

/// Where a language server sends its answer.
#[cfg_attr(not(test), expect(dead_code, reason = "only language servers use this"))]
pub struct RenameReply {
    sender: Sender<RenameAnswer>,
    wake: Box<dyn Fn() + Send>,
}

impl RenameReply {
    #[cfg_attr(not(test), expect(dead_code, reason = "only language servers call this"))]
    pub fn send(self, answer: RenameAnswer) {
        // Nobody listens any more once the rename has been cancelled.
        let _ = self.sender.send(answer);
        (self.wake)();
    }
}

pub struct PendingRename {
    receiver: Receiver<RenameAnswer>,
}

impl PendingRename {
    /// `wake` runs when the answer has arrived.
    pub fn new(wake: impl Fn() + Send + 'static) -> (RenameReply, Self) {
        let (sender, receiver) = bounded(1);
        let reply = RenameReply { sender, wake: Box::new(wake) };
        (reply, Self { receiver })
    }

    /// `None` as long as the language server is busy.
    pub fn poll(&self) -> Option<RenameAnswer> {
        match self.receiver.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("The language server did not answer.".to_owned())),
        }
    }
}
