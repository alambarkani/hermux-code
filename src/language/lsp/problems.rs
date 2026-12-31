use ropey::Rope;
use serde::Deserialize;
use serde_json::{Value, json};

use super::edits::LspRange;
use super::positions::PositionConverter;
use crate::language::problems::{Problem, Severity};
use crate::language::text::TextPosition;

pub fn client_capabilities() -> Value {
    json!({"relatedInformation": false, "versionSupport": false, "dataSupport": true})
}

/// Leaves out mere hints, which would clutter the code, and problems outside of the text.
pub fn read_problems(diagnostics: &Value, text: &Rope) -> Vec<Problem> {
    let diagnostics = diagnostics.as_array().map_or(&[][..], Vec::as_slice);
    if diagnostics.is_empty() {
        return Vec::new();
    }
    let converter = PositionConverter::new(text);
    diagnostics.iter().filter_map(|diagnostic| read_problem(diagnostic, text, &converter)).collect()
}

fn read_problem(diagnostic: &Value, text: &Rope, converter: &PositionConverter) -> Option<Problem> {
    let severity = match diagnostic["severity"].as_u64() {
        // Servers may leave the decision to the editor.
        Some(1) | None => Severity::Error,
        Some(2) => Severity::Warning,
        Some(3) => Severity::Information,
        Some(_) => return None,
    };
    let range = LspRange::deserialize(&diagnostic["range"]).ok()?;
    let (start, end) = visible_range(converter.to_editor(range.start)?, converter.to_editor(range.end)?, text);
    let code = match &diagnostic["code"] {
        Value::String(code) => code.clone(),
        Value::Number(code) => code.to_string(),
        _ => String::new(),
    };
    let source = diagnostic["source"].as_str().unwrap_or_default();
    Some(Problem {
        start,
        end,
        severity,
        message: diagnostic["message"].as_str()?.trim().to_owned(),
        origin: format!("{source} {code}").trim().to_owned(),
    })
}

/// Something missing is reported between two characters, where nothing could be underlined.
fn visible_range(start: TextPosition, end: TextPosition, text: &Rope) -> (TextPosition, TextPosition) {
    if start < end {
        return (start, end);
    }
    let line = text.line(start.line);
    let length = line.chars().take_while(|character| !matches!(character, '\n' | '\r')).count();
    let column = if start.column < length { start.column } else { length.saturating_sub(1) };
    let at = |column| TextPosition { line: start.line, column };
    (at(column), at(column + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problems_always_cover_something_and_hints_are_left_out() {
        let diagnostic = |severity: u8, line: usize, start: usize, end: usize| {
            let position = |character: usize| json!({"line": line, "character": character});
            let range = json!({"start": position(start), "end": position(end)});
            json!({"severity": severity, "range": range, "message": "m\n", "source": "rustc", "code": "E1"})
        };
        let text = Rope::from_str("😀 ab\nx");
        let columns = |diagnostic: Value| {
            let problems = read_problems(&json!([diagnostic]), &text);
            problems.first().map(|problem| (problem.start.column, problem.end.column))
        };
        assert_eq!(columns(diagnostic(1, 0, 3, 5)), Some((2, 4)));
        assert_eq!(columns(diagnostic(1, 0, 3, 3)), Some((2, 3)));
        assert_eq!(columns(diagnostic(1, 0, 5, 5)), Some((3, 4)));
        assert_eq!(columns(diagnostic(4, 0, 3, 5)), None);
        assert_eq!(columns(diagnostic(1, 9, 3, 5)), None);
        let problem = read_problems(&json!([diagnostic(2, 1, 0, 1)]), &text).remove(0);
        assert_eq!((problem.message.as_str(), problem.origin.as_str()), ("m", "rustc E1"));
        assert_eq!(problem.severity, Severity::Warning);
    }
}
