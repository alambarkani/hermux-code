use std::collections::HashMap;
use std::path::Path;

use ropey::Rope;
use serde_json::{Value, json};
use url::Url;

use crate::language::OpenDocument;
use crate::workspace::is_same_path;

pub fn uri_of(path: &Path) -> Result<Url, String> {
    Url::from_file_path(path).map_err(|()| format!("{} is not an absolute path.", path.display()))
}

/// The documents as the server knows them.
#[derive(Default)]
pub struct SyncedDocuments {
    synced: Vec<SyncedDocument>,
}

struct SyncedDocument {
    document: OpenDocument,
    uri: Url,
    version: i32,
}

/// A notification for the server.
pub struct Notification {
    pub method: &'static str,
    pub parameters: Value,
}

impl SyncedDocuments {
    /// Takes over the open documents and returns what the server has to be told about them.
    pub fn update(&mut self, current: &[OpenDocument], languages: &HashMap<String, String>) -> Vec<Notification> {
        let mut notifications = Vec::new();
        self.synced.retain(|synced| {
            let is_open = current.iter().any(|document| {
                is_same_path(&document.path, &synced.document.path) && document.language == synced.document.language
            });
            if !is_open {
                notifications.push(did_close(&synced.uri));
            }
            is_open
        });
        for document in current {
            let known = self.synced.iter_mut().find(|synced| is_same_path(&synced.document.path, &document.path));
            if let Some(known) = known {
                let has_changed = !is_same_text(&known.document.text, &document.text);
                known.document.text = document.text.clone();
                if has_changed {
                    known.version += 1;
                    notifications.push(did_change(known));
                }
                continue;
            }
            let (Ok(uri), Some(language_id)) = (uri_of(&document.path), languages.get(&document.language)) else {
                continue;
            };
            let opened = SyncedDocument { document: document.clone(), uri, version: 1 };
            notifications.push(did_open(&opened, language_id));
            self.synced.push(opened);
        }
        notifications
    }

    /// The path, address and text of each document.
    pub fn iter(&self) -> impl Iterator<Item = (&Path, &Url, &Rope)> {
        self.synced
            .iter()
            .map(|synced| (synced.document.path.as_path(), &synced.uri, &synced.document.text))
    }

    pub fn uri(&self, path: &Path) -> Option<&Url> {
        self.find(path).map(|synced| &synced.uri)
    }

    pub fn text(&self, path: &Path) -> Option<&Rope> {
        self.find(path).map(|synced| &synced.document.text)
    }

    fn find(&self, path: &Path) -> Option<&SyncedDocument> {
        self.synced.iter().find(|synced| is_same_path(&synced.document.path, path))
    }
}

fn is_same_text(first: &Rope, second: &Rope) -> bool {
    first.is_instance(second) || first == second
}

fn did_open(opened: &SyncedDocument, language_id: &str) -> Notification {
    Notification {
        method: "textDocument/didOpen",
        parameters: json!({
            "textDocument": {
                "uri": opened.uri,
                "languageId": language_id,
                "version": opened.version,
                "text": opened.document.text.to_string(),
            }
        }),
    }
}

fn did_change(changed: &SyncedDocument) -> Notification {
    Notification {
        method: "textDocument/didChange",
        parameters: json!({
            "textDocument": {"uri": changed.uri, "version": changed.version},
            "contentChanges": [{"text": changed.document.text.to_string()}],
        }),
    }
}

fn did_close(uri: &Url) -> Notification {
    Notification {
        method: "textDocument/didClose",
        parameters: json!({"textDocument": {"uri": uri}}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(name: &str, text: &str) -> OpenDocument {
        OpenDocument {
            path: std::env::temp_dir().join(name),
            language: "Rust".to_owned(),
            text: Rope::from_str(text),
        }
    }

    #[test]
    fn only_differences_are_sent() {
        let languages = HashMap::from([("Rust".to_owned(), "rust".to_owned())]);
        let mut documents = SyncedDocuments::default();
        let mut update = |current: &[OpenDocument]| -> Vec<&str> {
            let notifications = documents.update(current, &languages);
            notifications.iter().map(|notification| notification.method).collect()
        };
        assert_eq!(update(&[open("a.rs", "1"), open("b.rs", "1")]), ["textDocument/didOpen"; 2]);
        assert!(update(&[open("b.rs", "1"), open("a.rs", "1")]).is_empty());
        assert_eq!(update(&[open("a.rs", "2")]), ["textDocument/didClose", "textDocument/didChange"]);
    }
}
