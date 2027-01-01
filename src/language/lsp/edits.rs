use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};
use serde::de::IgnoredAny;
use serde_json::Value;
use url::Url;

use super::documents::{SyncedDocuments, path_of};
use super::positions::{LspPosition, PositionConverter};
use crate::language::rename::RenameAnswer;
use crate::language::text::{FileEdits, TextEdit};
use crate::workspace::is_same_path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkspaceEdit {
    #[serde(default)]
    changes: Option<BTreeMap<Url, Vec<LspTextEdit>>>,
    #[serde(default)]
    document_changes: Option<Vec<DocumentChange>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum DocumentChange {
    #[serde(rename_all = "camelCase")]
    Edits { text_document: DocumentIdentifier, edits: Vec<LspTextEdit> },
    /// Creating, renaming or deleting files, which the editor does not claim to support.
    FileOperation(IgnoredAny),
}

#[derive(Deserialize)]
struct DocumentIdentifier {
    uri: Url,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspTextEdit {
    pub range: LspRange,
    #[serde(deserialize_with = "without_carriage_returns")]
    pub new_text: String,
}

/// The editor ends lines with `\n` only. An edit can also end between `\r` and a `\n` that is already there.
fn without_carriage_returns<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(String::deserialize(deserializer)?.replace('\r', ""))
}

#[derive(Serialize, Deserialize)]
pub struct LspRange {
    pub start: LspPosition,
    pub end: LspPosition,
}

impl LspRange {
    /// Whether they overlap or meet.
    pub fn touches(&self, other: &Self) -> bool {
        self.start <= other.end && other.start <= self.end
    }
}

/// `None` if one of the edits does not fit the text.
pub fn convert_edits(edits: Vec<LspTextEdit>, converter: &PositionConverter) -> Option<Vec<TextEdit>> {
    edits
        .into_iter()
        .map(|edit| {
            Some(TextEdit {
                start: converter.to_editor(edit.range.start)?,
                end: converter.to_editor(edit.range.end)?,
                text: edit.new_text,
            })
        })
        .collect()
}

/// Reads the changes that a server wants to make, with positions as the editor counts them.
pub fn read_workspace_edit(edit: Value, documents: &SyncedDocuments) -> Result<Vec<FileEdits>, String> {
    let edit: Option<WorkspaceEdit> =
        serde_json::from_value(edit).map_err(|error| format!("The language server sent a broken answer: {error}"))?;
    let mut files: Vec<(PathBuf, Vec<LspTextEdit>)> = Vec::new();
    for (uri, edits) in edit.map(changed_files).transpose()?.unwrap_or_default() {
        let path =
            path_of(&uri).ok_or_else(|| format!("The language server wants to change {uri}, which is not a file."))?;
        match files.iter_mut().find(|(known, _)| is_same_path(known, &path)) {
            Some((_, known_edits)) => known_edits.extend(edits),
            None => files.push((path, edits)),
        }
    }
    files.retain(|(_, edits)| !edits.is_empty());
    files.into_iter().map(|(path, edits)| convert_file(path, edits, documents)).collect()
}

/// A rename always changes something.
pub fn read_rename(edit: Value, documents: &SyncedDocuments) -> RenameAnswer {
    let files = read_workspace_edit(edit, documents)?;
    if files.is_empty() {
        return Err("The language server found nothing to change.".to_owned());
    }
    Ok(files)
}

fn changed_files(edit: WorkspaceEdit) -> Result<Vec<(Url, Vec<LspTextEdit>)>, String> {
    let Some(changes) = edit.document_changes else {
        return Ok(edit.changes.unwrap_or_default().into_iter().collect());
    };
    changes
        .into_iter()
        .map(|change| match change {
            DocumentChange::Edits { text_document, edits } => Ok((text_document.uri, edits)),
            DocumentChange::FileOperation(_) => {
                Err("This change also creates, renames or deletes files, which is not supported yet.".to_owned())
            }
        })
        .collect()
}

fn convert_file(path: PathBuf, edits: Vec<LspTextEdit>, documents: &SyncedDocuments) -> Result<FileEdits, String> {
    let text = documents.text_or_file(&path)?;
    let edits = convert_edits(edits, &PositionConverter::new(&text))
        .ok_or_else(|| format!("The changes do not fit the text of {}.", path.display()))?;
    Ok(FileEdits { path, edits })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::lsp::documents::uri_of;
    use serde_json::json;
    use std::fs;

    fn edit(character: usize) -> Value {
        json!({
            "range": {"start": {"line": 0, "character": character}, "end": {"line": 0, "character": character + 1}},
            "newText": "x",
        })
    }

    #[test]
    fn edits_never_bring_carriage_returns() {
        let mut edit = edit(0);
        edit["newText"] = json!("a\r\nb\r");
        assert_eq!(serde_json::from_value::<LspTextEdit>(edit).unwrap().new_text, "a\nb");
    }

    #[test]
    fn both_forms_of_changes_are_read() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.rs");
        fs::write(&path, "😀abc").unwrap();
        let uri = uri_of(&path).unwrap();
        let mut changes = serde_json::Map::new();
        changes.insert(uri.to_string(), json!([edit(2), edit(4)]));
        let by_uri = json!({"changes": changes});
        let by_document = json!({"documentChanges": [
            {"textDocument": {"uri": uri, "version": 1}, "edits": [edit(2)]},
            {"textDocument": {"uri": uri, "version": null}, "edits": [edit(4)]},
        ]});
        for answer in [by_uri, by_document] {
            let files = read_workspace_edit(answer, &SyncedDocuments::default()).unwrap();
            assert_eq!(files.len(), 1);
            let columns: Vec<_> = files[0].edits.iter().map(|edit| edit.start.column).collect();
            assert_eq!(columns, [1, 3]);
        }
    }

    #[test]
    fn unusable_answers_are_explained() {
        let explain = |answer| read_rename(answer, &SyncedDocuments::default()).unwrap_err();
        assert!(explain(Value::Null).contains("nothing to change"));
        assert!(explain(json!({"changes": {}})).contains("nothing to change"));
        assert!(explain(json!({"changes": 1})).contains("broken answer"));
        let operation = json!({"documentChanges": [{"kind": "rename", "oldUri": "file:///a", "newUri": "file:///b"}]});
        assert!(explain(operation).contains("not supported"));
    }
}
