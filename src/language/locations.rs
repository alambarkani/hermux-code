use std::path::PathBuf;

use super::text::TextPosition;

/// A place in the code, such as where a name comes from or is used.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CodeLocation {
    pub path: PathBuf,
    pub start: TextPosition,
    pub end: TextPosition,
    /// The line on which it starts, to tell several places apart.
    pub line_text: String,
}
