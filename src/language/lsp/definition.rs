use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ropey::Rope;
use serde::Deserialize;
use serde_json::Value;
use url::Url;

use super::documents::{SyncedDocuments, path_of};
use super::edits::LspRange;
use super::positions::PositionConverter;
use crate::language::definition::Definition;

#[derive(Deserialize)]
struct LspLocation {
    uri: Url,
    range: LspRange,
}

/// Leaves out places that cannot be opened, such as files inside of archives.
pub fn read_definitions(answer: Value, documents: &SyncedDocuments) -> Vec<Definition> {
    let locations = match answer {
        Value::Array(locations) => locations,
        location => vec![location],
    };
    let mut texts: HashMap<PathBuf, Option<Rope>> = HashMap::new();
    let mut definitions = Vec::new();
    for location in locations {
        let Ok(location) = LspLocation::deserialize(location) else {
            continue;
        };
        let Some(path) = path_of(&location.uri) else {
            continue;
        };
        let text = texts.entry(path.clone()).or_insert_with(|| documents.text_or_file(&path).ok());
        let definition = text.as_ref().and_then(|text| convert(&path, &location.range, text));
        if let Some(definition) = definition.filter(|definition| !definitions.contains(definition)) {
            definitions.push(definition);
        }
    }
    definitions
}

fn convert(path: &Path, range: &LspRange, text: &Rope) -> Option<Definition> {
    let converter = PositionConverter::new(text);
    let start = converter.to_editor(range.start)?;
    Some(Definition {
        path: path.to_path_buf(),
        start,
        end: converter.to_editor(range.end)?,
        code: text.get_line(start.line)?.to_string().trim().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::text::TextPosition;
    use serde_json::json;

    #[test]
    fn definitions_are_read_from_files_and_broken_ones_left_out() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a b.rs");
        std::fs::write(&path, "\r\n  /*😀*/ fn a() {}\r\n").unwrap();
        let location = |path: &Path, line: usize| {
            let range = json!({"start": {"line": line, "character": 12}, "end": {"line": line, "character": 13}});
            json!({"uri": Url::from_file_path(path).unwrap(), "range": range})
        };
        let documents = SyncedDocuments::default();
        let found = read_definitions(
            json!([
                location(&path, 1),
                location(&path, 1),
                location(&path, 9),
                location(&folder.path().join("missing.rs"), 1),
                {"uri": "jar:file:///a.jar!/B.class", "range": location(&path, 1)["range"]},
            ]),
            &documents,
        );
        let [definition] = &found[..] else { panic!("{found:?}") };
        assert_eq!(definition.start, TextPosition { line: 1, column: 11 });
        assert_eq!(definition.code, "/*😀*/ fn a() {}");
        assert_eq!(read_definitions(location(&path, 1), &documents), found);
        assert!(read_definitions(Value::Null, &documents).is_empty());
    }
}
