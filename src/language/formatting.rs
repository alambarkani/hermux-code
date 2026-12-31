use std::path::PathBuf;

/// Asks for the edits that give an open document the usual layout.
#[derive(Clone, Debug)]
pub struct FormattingRequest {
    pub path: PathBuf,
    pub tab_size: usize,
    pub uses_spaces: bool,
    /// Whether the answer is still of use if the language server has to start first.
    pub waits_for_server: bool,
}
