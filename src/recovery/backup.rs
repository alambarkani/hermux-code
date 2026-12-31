use std::path::PathBuf;
use std::time::SystemTime;

use ropey::Rope;
use serde::{Deserialize, Serialize};

use crate::editor::document::Document;
use crate::editor::text_encoding::TextEncoding;
use crate::editor::text_file::FileFormat;

/// The unsaved state of one document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    /// Nothing for documents that were never saved.
    pub path: Option<PathBuf>,
    pub format: FileFormat,
    /// The encoding that the user has picked for reading the file, if any.
    #[serde(default)]
    pub chosen_encoding: Option<TextEncoding>,
    /// When the file was last changed as far as the editor knew, to notice changes of other programs.
    pub modified_on_disk: Option<SystemTime>,
    pub cursor: usize,
    #[serde(with = "rope_as_text")]
    pub text: Rope,
}

impl Backup {
    pub fn of(document: &Document) -> Self {
        Self {
            path: document.path().map(PathBuf::from),
            format: document.format,
            chosen_encoding: document.chosen_encoding(),
            modified_on_disk: document.modified_on_disk,
            cursor: document.primary().head,
            text: document.rope().clone(),
        }
    }
}

mod rope_as_text {
    use ropey::Rope;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(rope: &Rope, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(rope)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Rope, D::Error> {
        String::deserialize(deserializer).map(|text| Rope::from_str(&text))
    }
}
