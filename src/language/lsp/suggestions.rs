use ropey::Rope;
use serde::Deserialize;
use serde_json::{Value, json};

use super::code_info::read_markup;
use super::edits::{LspTextEdit, convert_edits};
use super::positions::PositionConverter;
use crate::language::suggestions::{Suggestion, SuggestionDetails, SuggestionKind, Suggestions};

const SNIPPET_FORMAT: u64 = 2;

pub fn client_capabilities() -> Value {
    json!({
        "contextSupport": true,
        "completionItem": {
            "snippetSupport": true,
            "labelDetailsSupport": true,
            "documentationFormat": ["markdown", "plaintext"],
            "resolveSupport": {"properties": ["documentation", "additionalTextEdits"]},
        },
    })
}

pub fn read_suggestions(mut answer: Value, text: Rope) -> Result<Suggestions, String> {
    let is_complete = answer["isIncomplete"] != Value::Bool(true);
    let items = if answer.is_array() { answer.take() } else { answer["items"].take() };
    let items = match items {
        Value::Array(items) => items,
        _ => Vec::new(),
    };
    let converter = PositionConverter::new(&text);
    let items = items.into_iter().filter_map(|item| read_suggestion(item, &converter)).collect();
    Ok(Suggestions { items, text, is_complete })
}

fn read_suggestion(item: Value, converter: &PositionConverter) -> Option<Suggestion> {
    let text = |value: &Value| value.as_str().map(|text| text.trim().to_owned()).unwrap_or_default();
    let label = item["label"].as_str()?.to_owned();
    let edit = Option::<LspTextEdit>::deserialize(&item["textEdit"]).ok()?;
    let (inserted, replaced) = match edit {
        Some(edit) => {
            let range = (converter.to_editor(edit.range.start)?, converter.to_editor(edit.range.end)?);
            (edit.new_text, Some(range))
        }
        None => (item["insertText"].as_str().unwrap_or(&label).to_owned(), None),
    };
    let label_details = &item["labelDetails"];
    let signature = Some(text(&label_details["description"])).filter(|text| !text.is_empty());
    Some(Suggestion {
        origin: text(&label_details["detail"]),
        signature: signature.unwrap_or_else(|| text(&item["detail"])),
        kind: read_kind(&item["kind"]),
        filter_text: item["filterText"].as_str().unwrap_or(&label).to_owned(),
        sort_text: item["sortText"].as_str().unwrap_or(&label).to_owned(),
        inserted,
        is_snippet: item["insertTextFormat"].as_u64() == Some(SNIPPET_FORMAT),
        replaced,
        details: read_details_of(&item, converter),
        label,
        handle: Some(item),
    })
}

pub fn read_details(answer: Value, converter: &PositionConverter) -> Result<SuggestionDetails, String> {
    Ok(read_details_of(&answer, converter))
}

fn read_details_of(item: &Value, converter: &PositionConverter) -> SuggestionDetails {
    let edits = Option::<Vec<LspTextEdit>>::deserialize(&item["additionalTextEdits"]).ok().flatten();
    SuggestionDetails {
        documentation: read_markup(&item["documentation"]),
        extra_edits: edits.and_then(|edits| convert_edits(edits, converter)).unwrap_or_default(),
    }
}

/// The protocol numbers the kinds.
fn read_kind(kind: &Value) -> SuggestionKind {
    match kind.as_u64() {
        Some(2 | 4) => SuggestionKind::Method,
        Some(3) => SuggestionKind::Function,
        Some(6) => SuggestionKind::Variable,
        Some(5 | 10 | 23) => SuggestionKind::Property,
        Some(7 | 8 | 13 | 22 | 25) => SuggestionKind::Type,
        Some(9) => SuggestionKind::Namespace,
        Some(12 | 20 | 21) => SuggestionKind::Constant,
        Some(14) => SuggestionKind::Keyword,
        Some(15) => SuggestionKind::Snippet,
        _ => SuggestionKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::text::TextPosition;

    #[test]
    fn suggestions_are_read_with_and_without_their_optional_parts() {
        let range = json!({"start": {"line": 0, "character": 3}, "end": {"line": 0, "character": 4}});
        let answer = json!({"isIncomplete": true, "items": [
            {
                "label": "area(…)", "kind": 2, "filterText": "area", "sortText": "1", "insertTextFormat": 2,
                "labelDetails": {"detail": " (as Shape)", "description": "fn(&self)"},
                "textEdit": {"range": range, "newText": "area($1)"},
                "additionalTextEdits": [{"range": range, "newText": "x"}],
            },
            {"label": "plain", "detail": "a word"},
            {"kind": 1},
        ]});
        let suggestions = read_suggestions(answer, Rope::from_str("😀 a")).unwrap();
        assert!(!suggestions.is_complete);
        let [method, plain] = &suggestions.items[..] else { panic!("{suggestions:?}") };
        let at = |column| TextPosition { line: 0, column };
        assert_eq!(method.replaced, Some((at(2), at(3))));
        assert_eq!((method.origin.as_str(), method.signature.as_str()), ("(as Shape)", "fn(&self)"));
        assert!(method.is_snippet && method.kind == SuggestionKind::Method);
        assert_eq!(method.details.extra_edits.len(), 1);
        assert_eq!((plain.inserted.as_str(), plain.replaced, plain.signature.as_str()), ("plain", None, "a word"));
    }

    #[test]
    fn a_plain_list_is_complete_and_nothing_is_an_empty_list() {
        let read = |answer| read_suggestions(answer, Rope::new()).unwrap();
        let suggestions = read(json!([{"label": "a"}]));
        assert!(suggestions.is_complete && suggestions.items.len() == 1);
        assert!(read(Value::Null).items.is_empty());
    }
}
