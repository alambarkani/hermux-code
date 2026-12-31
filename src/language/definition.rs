use std::path::PathBuf;

use super::text::TextPosition;

/// Where a name comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub path: PathBuf,
    pub start: TextPosition,
    pub end: TextPosition,
    /// The line of code, to tell several definitions apart.
    pub code: String,
}
