use std::collections::HashMap;

use eframe::egui::Color32;
use syntect::highlighting::Theme;

use crate::language::tokens::TokenKind;

/// The colours of code: by the rules of the syntax, and by what a language server says.
pub struct CodeTheme {
    pub syntax: Theme,
    kinds: HashMap<TokenKind, Color32>,
}

impl CodeTheme {
    pub fn new(syntax: Theme, kinds: HashMap<TokenKind, Color32>) -> Self {
        Self { syntax, kinds }
    }

    /// `None` leaves the colour to the syntax.
    pub fn kind_color(&self, kind: TokenKind) -> Option<Color32> {
        self.kinds.get(&kind).copied()
    }
}
