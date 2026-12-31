//! Explanations of existing code.

use std::ops::Range;

/// The parameters of the call around the cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParameterHints {
    pub signature: String,
    /// Bytes in the signature.
    pub current_parameter: Option<Range<usize>>,
    /// Markdown.
    pub documentation: String,
}
