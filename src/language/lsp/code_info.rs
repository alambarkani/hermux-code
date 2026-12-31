use std::ops::Range;

use serde_json::Value;

use crate::language::code_info::ParameterHints;

/// Reads the forms in which the protocol has text for people, as Markdown.
pub fn read_markup(value: &Value) -> String {
    let text = |value: &Value| value.as_str().unwrap_or_default().trim().to_owned();
    match value {
        Value::Array(parts) => {
            let parts: Vec<String> = parts.iter().map(read_markup).filter(|part| !part.is_empty()).collect();
            parts.join("\n\n")
        }
        Value::Object(marked) if marked.contains_key("language") => {
            format!("```{}\n{}\n```", text(&value["language"]), text(&value["value"]))
        }
        Value::Object(_) => text(&value["value"]),
        _ => text(value),
    }
}

pub fn read_explanation(answer: &Value) -> Option<String> {
    Some(read_markup(&answer["contents"])).filter(|text| !text.is_empty())
}

pub fn read_parameter_hints(answer: &Value) -> Option<ParameterHints> {
    let index = |value: &Value| value.as_u64().and_then(|index| usize::try_from(index).ok());
    let signatures = answer["signatures"].as_array()?;
    let signature = signatures.get(index(&answer["activeSignature"]).unwrap_or(0)).or_else(|| signatures.first())?;
    let label = signature["label"].as_str()?;
    let current = index(&signature["activeParameter"]).or_else(|| index(&answer["activeParameter"]));
    Some(ParameterHints {
        signature: label.to_owned(),
        current_parameter: current.and_then(|current| parameter_range(label, &signature["parameters"][current]["label"])),
        documentation: read_markup(&signature["documentation"]),
    })
}

/// Parameters are given as their text, or as start and end in UTF-16 units.
fn parameter_range(signature: &str, parameter: &Value) -> Option<Range<usize>> {
    if let Some(text) = parameter.as_str() {
        let start = signature.find(text)?;
        return Some(start..start + text.len());
    }
    let byte = |units: &Value| {
        let units = units.as_u64()?;
        let mut passed = 0;
        let found = signature.char_indices().find(|(_, character)| {
            let is_reached = passed >= units;
            passed += character.len_utf16() as u64;
            is_reached
        });
        Some(found.map_or(signature.len(), |(byte, _)| byte))
    };
    let range = byte(&parameter[0])?..byte(&parameter[1])?;
    (range.start < range.end).then_some(range)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn explanations_come_in_several_forms() {
        let explain = |contents: Value| read_explanation(&json!({"contents": contents}));
        assert_eq!(explain(json!({"kind": "markdown", "value": "*a*\n"})).as_deref(), Some("*a*"));
        assert_eq!(
            explain(json!([{"language": "go", "value": "func a()"}, "", "b"])).as_deref(),
            Some("```go\nfunc a()\n```\n\nb")
        );
        assert_eq!(explain(json!("")), None);
        assert_eq!(read_explanation(&Value::Null), None);
    }

    #[test]
    fn the_current_parameter_is_found_in_the_signature() {
        let current = |parameters: Value, active: usize| {
            let signature = json!({"label": "f(😀: A, b: B)", "parameters": parameters});
            let hints = read_parameter_hints(&json!({"signatures": [signature], "activeParameter": active})).unwrap();
            hints.current_parameter.map(|range| hints.signature[range].to_owned())
        };
        let offsets = json!([{"label": [2, 7]}, {"label": [9, 13]}]);
        assert_eq!(current(offsets.clone(), 0).as_deref(), Some("😀: A"));
        assert_eq!(current(offsets.clone(), 1).as_deref(), Some("b: B"));
        assert_eq!(current(offsets, 2), None);
        assert_eq!(current(json!([{"label": "b: B"}]), 0).as_deref(), Some("b: B"));
        assert_eq!(read_parameter_hints(&Value::Null), None);
    }
}
