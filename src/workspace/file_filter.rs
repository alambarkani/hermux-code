use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

/// Which files to search, as typed: comma-separated patterns relative to the open folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileFilter {
    /// Empty means all files.
    pub include: String,
    /// Wins over `include`.
    pub exclude: String,
}

impl FileFilter {
    pub fn is_active(&self) -> bool {
        [&self.include, &self.exclude].into_iter().any(|patterns| !split_patterns(patterns).is_empty())
    }

    /// Includes only the files of this folder. Its label is relative to the open folder, which is empty itself.
    pub fn include_only_folder(&mut self, folder_label: &str) {
        self.include = if folder_label.is_empty() {
            String::new()
        } else {
            format!("./{}", escape_pattern(folder_label))
        };
    }

    pub fn also_excluding(&self, patterns: &str) -> Self {
        Self { include: self.include.clone(), exclude: [&self.exclude, patterns].join(",") }
    }

    pub fn compile(&self) -> Result<CompiledFileFilter, String> {
        let include = parse_patterns(&self.include);
        let exclude = parse_patterns(&self.exclude);
        Ok(CompiledFileFilter {
            include: if include.is_empty() { None } else { Some(build_set(&include, PathPattern::file_globs)?) },
            exclude: build_set(&exclude, PathPattern::file_globs)?,
            excluded_folders: build_set(&exclude, |pattern| vec![pattern.glob.clone()])?,
        })
    }
}

/// Answers for labels of `relative_label`: relative to the open folder and with forward slashes.
#[derive(Clone, Debug)]
pub struct CompiledFileFilter {
    include: Option<GlobSet>,
    exclude: GlobSet,
    excluded_folders: GlobSet,
}

impl CompiledFileFilter {
    pub fn allows_file(&self, label: &str) -> bool {
        let label = fold_case(label);
        self.include.as_ref().is_none_or(|include| include.is_match(&label)) && !self.exclude.is_match(&label)
    }

    /// Whether nothing in the folder can be allowed, so that there is no need to look into it.
    pub fn excludes_folder(&self, label: &str) -> bool {
        self.excluded_folders.is_match(fold_case(label))
    }
}

struct PathPattern {
    typed: String,
    /// Matches a file, or a folder with everything inside.
    glob: String,
    matches_only_folders: bool,
}

impl PathPattern {
    fn parse(typed: &str) -> Self {
        const EVERYTHING: &str = "**";
        let path = fold_case(&typed.replace('\\', "/"));
        let is_from_open_folder = path.starts_with('/') || path.starts_with("./");
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
        let named = parts.iter().rposition(|part| *part != EVERYTHING).map_or(0, |last| last + 1);
        if named == 0 {
            return Self { typed: typed.to_owned(), glob: EVERYTHING.to_owned(), matches_only_folders: false };
        }
        let glob = parts[..named].join("/");
        let is_name = parts.len() == 1 && !is_from_open_folder;
        Self {
            typed: typed.to_owned(),
            glob: if is_name { format!("**/{glob}") } else { glob },
            matches_only_folders: path.ends_with('/') || named < parts.len(),
        }
    }

    fn file_globs(&self) -> Vec<String> {
        let mut globs = vec![format!("{}/**", self.glob)];
        if !self.matches_only_folders {
            globs.push(self.glob.clone());
        }
        globs
    }
}

fn parse_patterns(patterns: &str) -> Vec<PathPattern> {
    split_patterns(patterns).into_iter().map(PathPattern::parse).collect()
}

/// Splits at commas, except for those inside of `{a,b}` and `[,]`.
fn split_patterns(patterns: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut brace_depth = 0_usize;
    let mut characters = patterns.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        match character {
            '[' => {
                characters.next_if(|(_, next)| matches!(next, '!' | '^'));
                // A bracket right at the start is one of the listed characters.
                characters.next_if(|(_, next)| *next == ']');
                characters.by_ref().find(|(_, next)| *next == ']');
            }
            '{' => brace_depth += 1,
            '}' => brace_depth = brace_depth.saturating_sub(1),
            ',' if brace_depth == 0 => {
                parts.push(&patterns[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&patterns[start..]);
    parts.into_iter().map(str::trim).filter(|part| !part.is_empty()).collect()
}

fn build_set(patterns: &[PathPattern], globs: impl Fn(&PathPattern) -> Vec<String>) -> Result<GlobSet, String> {
    let mut set = GlobSetBuilder::new();
    for pattern in patterns {
        for glob in globs(pattern) {
            let glob = GlobBuilder::new(&glob)
                .literal_separator(true)
                .empty_alternates(true)
                .build()
                .map_err(|_| format!("Invalid file pattern: {}", pattern.typed))?;
            set.add(glob);
        }
    }
    set.build().map_err(|_| "The file patterns are too long.".to_owned())
}

/// Keeps signs of a path from being read as a pattern.
fn escape_pattern(path: &str) -> String {
    let mut escaped = String::with_capacity(path.len());
    for character in path.chars() {
        if matches!(character, '*' | '?' | '[' | ']' | '{' | '}' | ',') {
            escaped.extend(['[', character, ']']);
        } else {
            escaped.push(character);
        }
    }
    escaped
}

/// Windows ignores case in paths. The glob library could only do that for English letters.
fn fold_case(path: &str) -> String {
    if cfg!(windows) { path.to_lowercase() } else { path.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 9] = [
        "main.rs",
        "notes.txt",
        "src/app/mod.rs",
        "src/lib.rs",
        "src/tests/a1.rs",
        "tests/b2.txt",
        "tools/main.rs",
        "tools/src/run.py",
        "tools/tests",
    ];

    fn allowed(include: &str, exclude: &str) -> Vec<&'static str> {
        let filter = FileFilter { include: include.to_owned(), exclude: exclude.to_owned() };
        let filter = filter.compile().unwrap();
        FILES.into_iter().filter(|file| filter.allows_file(file)).collect()
    }

    fn excludes_folder(exclude: &str, folder: &str) -> bool {
        let filter = FileFilter { exclude: exclude.to_owned(), ..FileFilter::default() };
        filter.compile().unwrap().excludes_folder(folder)
    }

    #[test]
    fn names_match_files_and_whole_folders_at_any_depth() {
        assert_eq!(allowed("main.rs", ""), ["main.rs", "tools/main.rs"]);
        assert_eq!(allowed("*.txt", ""), ["notes.txt", "tests/b2.txt"]);
        assert_eq!(
            allowed("src", ""),
            ["src/app/mod.rs", "src/lib.rs", "src/tests/a1.rs", "tools/src/run.py"]
        );
        assert_eq!(allowed("tests", ""), ["src/tests/a1.rs", "tests/b2.txt", "tools/tests"]);
        assert_eq!(allowed("tests/", ""), ["src/tests/a1.rs", "tests/b2.txt"]);
        assert_eq!(allowed("**/tests/**", ""), ["src/tests/a1.rs", "tests/b2.txt"]);
    }

    #[test]
    fn paths_start_at_the_open_folder() {
        for path in ["src/app", r"src\app\", "./src/app", "/src/app/**"] {
            assert_eq!(allowed(path, ""), ["src/app/mod.rs"], "{path}");
        }
        assert_eq!(allowed("./src", ""), ["src/app/mod.rs", "src/lib.rs", "src/tests/a1.rs"]);
        assert_eq!(allowed("src/*.rs", ""), ["src/lib.rs"]);
        assert_eq!(allowed("src/**/*.rs", ""), ["src/app/mod.rs", "src/lib.rs", "src/tests/a1.rs"]);
        for everything in [".", "./", "**", "**/*", "*"] {
            assert_eq!(allowed(everything, ""), FILES, "{everything}");
        }
    }

    #[test]
    fn lists_ignore_spaces_and_empty_parts_and_exclude_wins() {
        assert_eq!(allowed("", ""), FILES);
        assert_eq!(allowed(" , ", ","), FILES);
        assert_eq!(allowed(" *.py ,, *.txt ", "tests"), ["notes.txt", "tools/src/run.py"]);
        assert_eq!(allowed("*.{py,txt}", "tools"), ["notes.txt", "tests/b2.txt"]);
        assert_eq!(allowed("[a,b]?.*", ""), ["src/tests/a1.rs", "tests/b2.txt"]);
        assert!(!FileFilter { include: " , ".to_owned(), ..FileFilter::default() }.is_active());
        assert!(FileFilter { exclude: "a".to_owned(), ..FileFilter::default() }.is_active());
    }

    #[cfg(windows)]
    #[test]
    fn case_is_ignored_like_windows_does() {
        assert_eq!(allowed("SRC/App", ""), ["src/app/mod.rs"]);
        let filter = FileFilter { include: "übung".to_owned(), ..FileFilter::default() };
        assert!(filter.compile().unwrap().allows_file("Übung/a.txt"));
    }

    #[test]
    fn folders_are_excluded_when_nothing_in_them_can_be_allowed() {
        for pattern in ["src", "src/", "./src", "src/**", "**/src/**", "*", "**"] {
            assert!(excludes_folder(pattern, "src"), "{pattern}");
        }
        for pattern in ["", "src/app", "src/**/*.rs", "*.rs", "lib"] {
            assert!(!excludes_folder(pattern, "src"), "{pattern}");
        }
    }

    #[test]
    fn invalid_patterns_are_named() {
        for pattern in ["src/{a,b", "[a", "a}"] {
            let filter = FileFilter { exclude: format!("*.rs, {pattern}"), ..FileFilter::default() };
            assert_eq!(filter.compile().unwrap_err(), format!("Invalid file pattern: {pattern}"));
        }
    }

    #[test]
    fn folders_with_signs_of_patterns_include_only_their_own_files() {
        for folder in ["app/[id]", "a,b", "{x,y}", "[[...slug]]", "a!-b"] {
            let mut filter = FileFilter::default();
            filter.include_only_folder(folder);
            let filter = filter.compile().unwrap();
            assert!(filter.allows_file(&format!("{folder}/page.tsx")), "{folder}");
            assert!(!filter.allows_file(&format!("other/{folder}/page.tsx")), "{folder}");
            assert!(!filter.allows_file("app/i/page.tsx") && !filter.allows_file("a/page.tsx"), "{folder}");
        }
        let mut filter = FileFilter { include: "src".to_owned(), ..FileFilter::default() };
        filter.include_only_folder("");
        assert!(!filter.is_active());
    }
}
