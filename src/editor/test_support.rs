use std::path::PathBuf;

use super::document::Document;
use super::text_file::{FileFormat, LineEnding, LoadedText};

pub fn document(text: &str) -> Document {
    let loaded = LoadedText {
        text: text.to_owned(),
        format: FileFormat {
            line_ending: LineEnding::Lf,
            ..FileFormat::default()
        },
        ..LoadedText::default()
    };
    Document::from_loaded(PathBuf::from("test.txt"), loaded)
}
