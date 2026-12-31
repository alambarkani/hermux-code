use std::collections::HashMap;

use ropey::Rope;
use serde_json::{Value, json};

use super::positions::{LspPosition, PositionConverter};
use crate::language::rename::TextPosition;
use crate::language::tokens::{Token, TokenKind};

const NUMBERS_PER_TOKEN: usize = 5;

/// The names of the protocol. Servers may use others, which their extension has to explain.
const STANDARD_TYPES: &[&str] = &[
    "namespace", "type", "class", "enum", "interface", "struct", "typeParameter", "parameter", "variable",
    "property", "enumMember", "event", "function", "method", "macro", "keyword", "modifier", "comment",
    "string", "number", "regexp", "operator", "decorator", "label",
];

pub fn client_capabilities() -> Value {
    json!({
        "requests": {"full": true},
        "tokenTypes": STANDARD_TYPES,
        "tokenModifiers": [],
        "formats": ["relative"],
        "overlappingTokenSupport": false,
        "multilineTokenSupport": false,
        "augmentsSyntaxTokens": true,
    })
}

/// Tells what the numbers mean by which a server refers to its token types.
pub struct TokenLegend {
    kinds: Vec<Option<TokenKind>>,
}

impl TokenLegend {
    /// `None` if the server does not classify tokens. The extension's names come before the standard.
    pub fn read(server_capabilities: &Value, extension_kinds: &HashMap<String, TokenKind>) -> Option<Self> {
        let provider = &server_capabilities["semanticTokensProvider"];
        if !matches!(&provider["full"], Value::Bool(true) | Value::Object(_)) {
            return None;
        }
        let kinds = provider["legend"]["tokenTypes"]
            .as_array()?
            .iter()
            .map(|name| {
                let name = name.as_str()?;
                extension_kinds.get(name).copied().or_else(|| standard_kind(name))
            })
            .collect();
        Some(Self { kinds })
    }

    /// Reads the tokens of all lines. Each is given relative to the one before it.
    pub fn decode(&self, answer: &Value, text: &Rope) -> Vec<Vec<Token>> {
        let numbers: Vec<usize> = answer["data"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|number| number.as_u64().and_then(|number| usize::try_from(number).ok()).unwrap_or(0))
            .collect();
        let converter = PositionConverter::new(text);
        let mut lines = vec![Vec::new(); text.len_lines()];
        let mut start = LspPosition { line: 0, character: 0 };
        for token in numbers.as_chunks::<NUMBERS_PER_TOKEN>().0 {
            let [line_step, character_step, length, type_index, _modifiers] = *token;
            if line_step > 0 {
                start = LspPosition { line: start.line.saturating_add(line_step), character: 0 };
            }
            start.character = start.character.saturating_add(character_step);
            let end = LspPosition { line: start.line, character: start.character.saturating_add(length) };
            let Some(kind) = self.kinds.get(type_index).copied().flatten() else {
                continue;
            };
            if let (Some(start), Some(end)) = (converter.to_editor(start), converter.to_editor(end))
                && start.line == end.line
                && start.column < end.column
            {
                let range = byte_in_line(text, start)..byte_in_line(text, end);
                lines[start.line].push(Token { range, kind });
            }
        }
        lines
    }
}

fn byte_in_line(text: &Rope, position: TextPosition) -> usize {
    text.line(position.line).char_to_byte(position.column)
}

fn standard_kind(name: &str) -> Option<TokenKind> {
    match name {
        "class" | "enum" | "interface" | "struct" => Some(TokenKind::Type),
        "enumMember" => Some(TokenKind::Constant),
        "event" => Some(TokenKind::Property),
        "modifier" => Some(TokenKind::Keyword),
        "regexp" => Some(TokenKind::String),
        _ => TokenKind::from_name(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legend(names: &[&str], extension_kinds: &[(&str, TokenKind)]) -> TokenLegend {
        let capabilities = json!({"semanticTokensProvider": {"full": true, "legend": {"tokenTypes": names}}});
        let extension_kinds =
            extension_kinds.iter().map(|(name, kind)| ((*name).to_owned(), *kind)).collect();
        TokenLegend::read(&capabilities, &extension_kinds).unwrap()
    }

    #[test]
    fn positions_are_relative_and_count_wide_characters_twice() {
        let legend = legend(&["struct", "special", "mystery"], &[("special", TokenKind::Macro)]);
        let text = Rope::from_str("😀 ab cd\n\n  ef gh");
        let answer = json!({"data": [0, 3, 2, 0, 0, 0, 3, 2, 1, 0, 2, 2, 2, 0, 0, 0, 3, 2, 2, 0]});
        let token = |range, kind| Token { range, kind };
        assert_eq!(
            legend.decode(&answer, &text),
            [
                vec![token(5..7, TokenKind::Type), token(8..10, TokenKind::Macro)],
                vec![],
                vec![token(2..4, TokenKind::Type)],
            ]
        );
    }

    #[test]
    fn broken_answers_are_harmless() {
        let legend = legend(&["struct"], &[]);
        let text = Rope::from_str("ab");
        for data in [json!(null), json!([1, 2]), json!([9, 0, 1, 0, 0]), json!([0, 0, 1, 7, 0]), json!([0, -1, 0, 0, 0])] {
            assert_eq!(legend.decode(&json!({"data": data}), &text), [vec![]]);
        }
        assert!(TokenLegend::read(&json!({}), &HashMap::new()).is_none());
    }
}
