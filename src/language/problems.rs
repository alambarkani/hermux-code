//! Mistakes in code, as language servers report them.

use std::path::PathBuf;
use std::sync::Arc;

use ropey::Rope;

use super::text::TextPosition;

/// The most severe comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    Information,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub start: TextPosition,
    pub end: TextPosition,
    pub severity: Severity,
    pub message: String,
    /// Who found it and by which rule, such as `rustc E0308`.
    pub origin: String,
}

/// All problems of a file, which replace earlier ones.
#[derive(Clone, Debug)]
pub struct FileProblems {
    pub path: PathBuf,
    /// The text that all positions refer to.
    pub text: Rope,
    pub problems: Vec<Problem>,
}

/// Takes the problems of any file, open or not, from any thread.
pub type ProblemReceiver = Arc<dyn Fn(FileProblems) + Send + Sync>;
