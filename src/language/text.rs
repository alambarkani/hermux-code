use std::path::PathBuf;

/// Both numbers start at zero, and columns count characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPosition {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub start: TextPosition,
    pub end: TextPosition,
    pub text: String,
}

/// A place in an open document.
#[derive(Clone, Debug)]
pub struct CodePosition {
    pub path: PathBuf,
    pub position: TextPosition,
}
