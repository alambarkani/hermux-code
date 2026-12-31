use ropey::Rope;
use serde_json::{Value, json};

use super::edits::{LspTextEdit, convert_edits};
use super::positions::PositionConverter;
use crate::language::formatting::FormattingRequest;
use crate::language::text::TextEdit;

pub fn formatting_options(request: &FormattingRequest) -> Value {
    json!({"tabSize": request.tab_size, "insertSpaces": request.uses_spaces})
}

/// Servers answer with nothing if the layout is already fine.
pub fn read_formatting(answer: Value, text: &Rope) -> Result<Vec<TextEdit>, String> {
    let edits: Option<Vec<LspTextEdit>> =
        serde_json::from_value(answer).map_err(|error| format!("The language server sent a broken answer: {error}"))?;
    convert_edits(edits.unwrap_or_default(), &PositionConverter::new(text))
        .ok_or_else(|| "The changes of the language server do not fit the text.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_nothing_and_nonsense_are_told_apart() {
        let text = Rope::from_str("😀 a\n");
        let edit = |line: usize| {
            let position = |character: usize| json!({"line": line, "character": character});
            json!([{"range": {"start": position(2), "end": position(3)}, "newText": ""}])
        };
        let edits = read_formatting(edit(0), &text).unwrap();
        assert_eq!((edits[0].start.column, edits[0].end.column), (1, 2));
        assert_eq!(read_formatting(Value::Null, &text), Ok(Vec::new()));
        assert!(read_formatting(edit(7), &text).unwrap_err().contains("do not fit"));
        assert!(read_formatting(json!("x"), &text).unwrap_err().contains("broken answer"));
    }
}
