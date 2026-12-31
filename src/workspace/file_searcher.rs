use std::path::Path;
use std::{fs, io};

use grep_regex::RegexMatcher;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink};

use crate::editor::text_decoding::Decoding;
use crate::editor::text_file::{LoadError, MAX_FILE_BYTES};

/// Searches files for the characters that the editor would show.
pub struct FileSearcher {
    searcher: Searcher,
    decoding: Decoding,
}

impl FileSearcher {
    pub fn new(decoding: Decoding) -> Self {
        let searcher = SearcherBuilder::new().binary_detection(BinaryDetection::quit(0)).line_number(true).build();
        Self { searcher, decoding }
    }

    pub fn search(&mut self, matcher: &RegexMatcher, path: &Path, sink: impl Sink<Error = io::Error>) -> io::Result<()> {
        if fs::metadata(path)?.len() > MAX_FILE_BYTES {
            return self.searcher.search_path(matcher, path, sink);
        }
        let bytes = fs::read(path)?;
        match self.decoding.decode(&bytes) {
            Ok(decoded) => self.searcher.search_slice(matcher, decoded.text.as_bytes(), sink),
            Err(LoadError::Binary) => Ok(()),
            // Most of the text can still be found.
            Err(_) => self.searcher.search_slice(matcher, &bytes, sink),
        }
    }
}
