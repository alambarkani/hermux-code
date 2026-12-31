use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use ropey::Rope;
use serde::Deserialize;
use serde_json::Value;
use url::Url;

use super::documents::{SyncedDocuments, path_of};
use super::edits::LspRange;
use super::positions::PositionConverter;
use crate::language::locations::CodeLocation;

#[derive(Deserialize)]
struct LspLocation {
    uri: Url,
    range: LspRange,
}

/// Leaves out places that cannot be opened, such as files inside of archives.
pub fn read_locations(answer: Value, documents: &SyncedDocuments) -> Vec<CodeLocation> {
    let locations = match answer {
        Value::Array(locations) => locations,
        location => vec![location],
    };
    let places: Vec<(PathBuf, LspRange)> = locations
        .into_iter()
        .filter_map(|location| {
            let location = LspLocation::deserialize(location).ok()?;
            Some((path_of(&location.uri)?, location.range))
        })
        .collect();
    let mut texts: HashMap<&Path, Rope> = HashMap::new();
    for (path, _) in &places {
        if !texts.contains_key(path.as_path())
            && let Ok(text) = documents.text_or_file(path)
        {
            texts.insert(path, text);
        }
    }
    // A name can be used many times in a file, whose lines are only counted once.
    let converters: HashMap<&Path, PositionConverter> =
        texts.iter().map(|(path, text)| (*path, PositionConverter::new(text))).collect();
    let mut seen = HashSet::new();
    places
        .iter()
        .filter_map(|(path, range)| {
            let path = path.as_path();
            convert(path, range, texts.get(path)?, converters.get(path)?)
        })
        .filter(|location| seen.insert(location.clone()))
        .collect()
}

fn convert(path: &Path, range: &LspRange, text: &Rope, converter: &PositionConverter) -> Option<CodeLocation> {
    let start = converter.to_editor(range.start)?;
    Some(CodeLocation {
        path: path.to_path_buf(),
        start,
        end: converter.to_editor(range.end)?,
        line_text: text.get_line(start.line)?.to_string().trim_end().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::text::TextPosition;
    use serde_json::json;

    #[test]
    fn locations_are_read_from_files_and_broken_ones_left_out() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a b.rs");
        std::fs::write(&path, "\r\n  /*😀*/ fn a() {}\r\n").unwrap();
        let location = |path: &Path, line: usize| {
            let range = json!({"start": {"line": line, "character": 12}, "end": {"line": line, "character": 13}});
            json!({"uri": Url::from_file_path(path).unwrap(), "range": range})
        };
        let documents = SyncedDocuments::default();
        let found = read_locations(
            json!([
                location(&path, 1),
                location(&path, 1),
                location(&path, 9),
                location(&folder.path().join("missing.rs"), 1),
                {"uri": "jar:file:///a.jar!/B.class", "range": location(&path, 1)["range"]},
            ]),
            &documents,
        );
        let [location_found] = &found[..] else { panic!("{found:?}") };
        assert_eq!(location_found.start, TextPosition { line: 1, column: 11 });
        assert_eq!(location_found.line_text, "  /*😀*/ fn a() {}");
        assert_eq!(read_locations(location(&path, 1), &documents), found);
        assert!(read_locations(Value::Null, &documents).is_empty());
    }
}
