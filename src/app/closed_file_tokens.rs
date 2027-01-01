use std::path::Path;

use crate::language::tokens::DocumentTokens;
use crate::workspace::is_same_path;

const CAPACITY: usize = 50;

/// What language servers have said about the words in files that are now closed, so that they look
/// the same when they are opened again. Servers need a while to answer for a newly opened file.
#[derive(Default)]
pub struct ClosedFileTokens {
    /// The latest at the end.
    files: Vec<ClosedFile>,
}

struct ClosedFile {
    language: String,
    tokens: DocumentTokens,
}

impl ClosedFileTokens {
    pub fn remember(&mut self, language: &str, tokens: DocumentTokens) {
        self.files.retain(|file| !is_same_path(&file.tokens.path, &tokens.path));
        if self.files.len() == CAPACITY {
            self.files.remove(0);
        }
        self.files.push(ClosedFile { language: language.to_owned(), tokens });
    }

    pub fn take(&mut self, path: &Path, language: &str) -> Option<DocumentTokens> {
        let index = self.files.iter().position(|file| is_same_path(&file.tokens.path, path))?;
        let file = self.files.remove(index);
        (file.language == language).then_some(file.tokens)
    }

    pub fn clear(&mut self) {
        self.files.clear();
    }
}

#[cfg(test)]
mod tests {
    use ropey::Rope;

    use super::*;

    #[test]
    fn tokens_are_returned_once_for_the_same_language_and_the_oldest_are_forgotten() {
        let mut closed = ClosedFileTokens::default();
        let tokens = |path: String| DocumentTokens { path: path.into(), text: Rope::new(), lines: Vec::new() };
        for number in 0..=CAPACITY {
            closed.remember("Rust", tokens(format!("{number}.rs")));
        }
        closed.remember("Rust", tokens("2.rs".to_owned()));
        assert_eq!(closed.files.len(), CAPACITY);
        assert!(closed.take(Path::new("0.rs"), "Rust").is_none());
        assert!(closed.take(Path::new("1.rs"), "Go").is_none());
        assert!(closed.take(Path::new("2.rs"), "Rust").is_some());
        assert!(closed.take(Path::new("2.rs"), "Rust").is_none());
    }
}
