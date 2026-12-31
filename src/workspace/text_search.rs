use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

use crossbeam_channel::{Receiver, Sender, unbounded};
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::sinks::Lossy;
use ignore::WalkState;
use regex::Regex;

use super::file_filter::{CompiledFileFilter, FileFilter};
use super::file_index::workspace_walker;
use super::file_searcher::FileSearcher;
use super::relative_label;
use crate::editor::find::SearchQuery;
use crate::editor::text_decoding::Decoding;

const MAX_RESULTS: usize = 10_000;
const MAX_PREVIEW_CHARS: usize = 250;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMatch {
    pub line: usize,
    /// Character columns of the first match on the line.
    pub columns: Range<usize>,
    /// The line without its indentation, and the highlighted characters in it.
    pub preview: String,
    pub preview_match: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMatches {
    pub path: PathBuf,
    pub label: String,
    pub lines: Vec<LineMatch>,
}

enum SearchMessage {
    File(FileMatches),
    Finished { hit_limit: bool },
}

/// What to look for, and in which files.
struct Criteria {
    matcher: RegexMatcher,
    /// Finds the match in a line that the matcher has found.
    regex: Regex,
    filter: CompiledFileFilter,
    decoding: Decoding,
}

impl Criteria {
    fn compile(query: &SearchQuery, filter: &FileFilter, decoding: Decoding) -> Result<Self, String> {
        let invalid = "Invalid regular expression";
        let matcher = RegexMatcherBuilder::new()
            .case_insensitive(!query.matches_case)
            .line_terminator(Some(b'\n'))
            .build(&query.regex_source());
        Ok(Self {
            regex: query.compile().map_err(|_| invalid)?,
            matcher: matcher.map_err(|_| invalid)?,
            filter: filter.compile()?,
            decoding,
        })
    }
}

/// Searches file contents on worker threads and hands over results as they arrive.
#[derive(Default)]
pub struct TextSearch {
    pub results: Vec<FileMatches>,
    pub is_running: bool,
    pub hit_limit: bool,
    pub error: Option<String>,
    receiver: Option<Receiver<SearchMessage>>,
    cancelled: Arc<AtomicBool>,
}

impl TextSearch {
    pub fn start(
        &mut self,
        root: &Path,
        query: &SearchQuery,
        filter: &FileFilter,
        decoding: Decoding,
        wake: impl Fn() + Send + Sync + 'static,
    ) {
        self.clear();
        if query.is_empty() {
            return;
        }
        let criteria = match Criteria::compile(query, filter, decoding) {
            Ok(criteria) => criteria,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let (sender, receiver) = unbounded();
        self.receiver = Some(receiver);
        self.is_running = true;
        let cancelled = Arc::clone(&self.cancelled);
        let root = root.to_path_buf();
        thread::spawn(move || {
            let hit_limit = search_folder(&root, &criteria, &cancelled, &sender, &wake);
            let _ = sender.send(SearchMessage::Finished { hit_limit });
            wake();
        });
    }

    pub fn clear(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        *self = Self::default();
    }

    pub fn poll(&mut self) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        let mut received_files = false;
        for message in receiver.try_iter() {
            match message {
                SearchMessage::File(file) => {
                    self.results.push(file);
                    received_files = true;
                }
                SearchMessage::Finished { hit_limit } => {
                    self.is_running = false;
                    self.hit_limit = hit_limit;
                }
            }
        }
        if received_files {
            self.results.sort_by(|first, second| first.label.cmp(&second.label));
        }
    }

    pub fn match_count(&self) -> usize {
        self.results.iter().map(|file| file.lines.len()).sum()
    }
}

impl Drop for TextSearch {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

fn search_folder(
    root: &Path,
    criteria: &Criteria,
    cancelled: &AtomicBool,
    sender: &Sender<SearchMessage>,
    wake: &(dyn Fn() + Sync),
) -> bool {
    let Criteria { matcher, regex, filter, decoding } = criteria;
    let found = AtomicUsize::new(0);
    workspace_walker(root).build_parallel().run(|| {
        let mut searcher = FileSearcher::new(*decoding);
        let found = &found;
        Box::new(move |entry| {
            if cancelled.load(Ordering::Relaxed) || found.load(Ordering::Relaxed) >= MAX_RESULTS {
                return WalkState::Quit;
            }
            let Ok(entry) = entry else {
                return WalkState::Continue;
            };
            let Some(kind) = entry.file_type() else {
                return WalkState::Continue;
            };
            let label = relative_label(Some(root), entry.path());
            if kind.is_dir() && entry.depth() > 0 && filter.excludes_folder(&label) {
                return WalkState::Skip;
            }
            if !kind.is_file() || !filter.allows_file(&label) {
                return WalkState::Continue;
            }
            let mut lines = Vec::new();
            let sink = Lossy(|number, text| {
                lines.extend(describe_line(regex, number as usize - 1, text));
                Ok(!cancelled.load(Ordering::Relaxed) && lines.len() < MAX_RESULTS)
            });
            let _ = searcher.search(matcher, entry.path(), sink);
            if !lines.is_empty() {
                found.fetch_add(lines.len(), Ordering::Relaxed);
                let _ = sender.send(SearchMessage::File(FileMatches {
                    label,
                    path: entry.path().to_path_buf(),
                    lines,
                }));
                wake();
            }
            WalkState::Continue
        })
    });
    found.load(Ordering::Relaxed) >= MAX_RESULTS
}

fn describe_line(regex: &Regex, line: usize, text: &str) -> Option<LineMatch> {
    let text = text.trim_end_matches(['\n', '\r']);
    let found = regex.find(text).filter(|found| !found.is_empty())?;
    let start = text[..found.start()].chars().count();
    Some(LineMatch::new(line, start..start + found.as_str().chars().count(), text))
}

impl LineMatch {
    /// `text` is the whole line without its line break.
    pub fn new(line: usize, columns: Range<usize>, text: &str) -> Self {
        let indentation = text.chars().take_while(|character| character.is_whitespace()).count();
        // Long lines are cut so the match stays visible.
        let skipped = indentation.max(columns.start.saturating_sub(40)).min(columns.start);
        let preview: String = text.chars().skip(skipped).take(MAX_PREVIEW_CHARS).collect();
        let preview_length = preview.chars().count();
        let preview_match =
            (columns.start - skipped).min(preview_length)..(columns.end - skipped).min(preview_length);
        Self { line, columns, preview, preview_match }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    use crate::editor::text_encoding::TextEncoding;

    const DECODING: Decoding = Decoding::Detected { fallback: TextEncoding::WESTERN };

    fn search(root: &Path, query: &SearchQuery) -> TextSearch {
        search_filtered(root, query, &FileFilter::default())
    }

    fn search_filtered(root: &Path, query: &SearchQuery, filter: &FileFilter) -> TextSearch {
        let mut search = TextSearch::default();
        start_and_finish(&mut search, root, query, filter);
        search
    }

    fn start_and_finish(search: &mut TextSearch, root: &Path, query: &SearchQuery, filter: &FileFilter) {
        let (sender, wakes) = unbounded();
        search.start(root, query, filter, DECODING, move || {
            let _ = sender.send(());
        });
        while search.is_running {
            wakes.recv_timeout(Duration::from_secs(10)).expect("the search finishes");
            search.poll();
        }
    }

    fn query(pattern: &str) -> SearchQuery {
        SearchQuery {
            pattern: pattern.to_owned(),
            ..SearchQuery::default()
        }
    }

    fn labels(search: &TextSearch) -> Vec<&str> {
        search.results.iter().map(|file| file.label.as_str()).collect()
    }

    #[test]
    fn filters_choose_among_the_files_that_are_not_ignored() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["src/a.rs", "src/ignored.rs", "src/a.txt", "vendor/src/b.rs", ".git/c.rs"] {
            let path = folder.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "needle").unwrap();
        }
        fs::write(folder.path().join(".gitignore"), "ignored.rs").unwrap();
        let filter = |include: &str, exclude: &str| FileFilter {
            include: include.to_owned(),
            exclude: exclude.to_owned(),
        };
        let found = |filter: &FileFilter| {
            let search = search_filtered(folder.path(), &query("needle"), filter);
            labels(&search).join(" ")
        };
        assert_eq!(found(&filter("*.rs, ignored.rs", "")), "src/a.rs vendor/src/b.rs");
        assert_eq!(found(&filter("*.rs", "vendor")), "src/a.rs");
        assert_eq!(found(&filter("", "*.rs")), "src/a.txt");
        let invalid = search_filtered(folder.path(), &query("needle"), &filter("{a", ""));
        assert_eq!(invalid.error.as_deref(), Some("Invalid file pattern: {a"));
        assert!(invalid.results.is_empty());
    }

    #[test]
    fn results_of_an_earlier_search_never_arrive_in_the_next_one() {
        let folder = tempfile::tempdir().unwrap();
        for index in 0..200 {
            fs::write(folder.path().join(format!("old{index}.txt")), "old").unwrap();
        }
        fs::write(folder.path().join("new.txt"), "new").unwrap();
        let mut search = TextSearch::default();
        search.start(folder.path(), &query("old"), &FileFilter::default(), DECODING, || {});
        start_and_finish(&mut search, folder.path(), &query("new"), &FileFilter::default());
        assert_eq!(labels(&search), ["new.txt"]);
    }

    #[test]
    fn results_have_positions_and_skip_binary_and_ignored_files() {
        let folder = tempfile::tempdir().unwrap();
        let files: [(&str, &[u8]); 4] = [
            (".gitignore", b"skipped.txt"),
            ("skipped.txt", b"needle"),
            ("binary.bin", b"\0needle"),
            ("a.txt", "one\r\n    \u{e9} Needle here\r\n".as_bytes()),
        ];
        for (name, content) in files {
            fs::write(folder.path().join(name), content).unwrap();
        }
        let query = SearchQuery {
            pattern: "needle".to_owned(),
            ..SearchQuery::default()
        };
        let found = search(folder.path(), &query);
        assert_eq!(found.results.len(), 1);
        assert_eq!(found.results[0].label, "a.txt");
        assert_eq!(
            found.results[0].lines,
            [LineMatch {
                line: 1,
                columns: 6..12,
                preview: "\u{e9} Needle here".to_owned(),
                preview_match: 2..8
            }]
        );
    }

    #[test]
    fn letters_are_found_in_every_encoding_at_the_position_that_the_editor_shows() {
        let folder = tempfile::tempdir().unwrap();
        let text = "one\r\n  \u{e9}\u{e9} caf\u{e9}\r\n";
        let utf16 = TextEncoding::Utf16Le.encode(text).unwrap();
        let files = [
            ("marked.txt", [TextEncoding::Utf16Le.mark(), utf16.as_ref()].concat()),
            ("unmarked.txt", utf16.to_vec()),
            ("utf8.txt", text.as_bytes().to_vec()),
            ("western.txt", TextEncoding::WESTERN.encode(text).unwrap().into_owned()),
        ];
        for (name, content) in &files {
            fs::write(folder.path().join(name), content).unwrap();
        }
        let found = search(folder.path(), &query("CAF\u{c9}"));
        assert_eq!(labels(&found), files.map(|(name, _)| name));
        for file in &found.results {
            let [line] = file.lines.as_slice() else { panic!("{file:?}") };
            assert_eq!((line.line, line.columns.clone()), (1, 5..9), "{}", file.label);
            assert_eq!(line.preview, "\u{e9}\u{e9} caf\u{e9}");
        }
    }

    #[test]
    fn files_that_are_not_valid_are_still_searched() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("a.txt"), b"\xEF\xBB\xBFneedle \xE9").unwrap();
        assert_eq!(labels(&search(folder.path(), &query("needle"))), ["a.txt"]);
    }

    #[test]
    fn invalid_regular_expressions_report_an_error() {
        let query = SearchQuery {
            pattern: "(".to_owned(),
            is_regex: true,
            ..SearchQuery::default()
        };
        assert!(search(Path::new("."), &query).error.is_some());
    }
}
