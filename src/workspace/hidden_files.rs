use std::path::Path;

use serde::Deserialize;

use super::file_filter::{CompiledFileFilter, FileFilter};
use super::is_in_folder_with;

/// Which files an extension hides, and in which kind of folder.
#[derive(Clone, Debug, Deserialize)]
pub struct HidingRule {
    /// A file that the open folder or one above it has to contain.
    with_file: String,
    /// Written like the patterns of the search.
    patterns: Vec<String>,
}

impl HidingRule {
    pub fn check(&self) -> Result<(), String> {
        exclusion(&self.patterns.join(",")).compile().map(|_| ())
    }
}

/// The files of a folder that are left out of the explorer, quick open and the search.
#[derive(Clone, Debug, Default)]
pub struct HiddenFiles {
    patterns: String,
    filter: Option<CompiledFileFilter>,
}

impl HiddenFiles {
    pub fn in_folder<'a>(root: &Path, rules: impl IntoIterator<Item = &'a HidingRule>) -> Self {
        let applying = rules.into_iter().filter(|rule| is_in_folder_with(root, &rule.with_file));
        let patterns: Vec<&str> = applying.flat_map(|rule| rule.patterns.iter().map(String::as_str)).collect();
        let patterns = patterns.join(",");
        let filter = if patterns.is_empty() { None } else { exclusion(&patterns).compile().ok() };
        Self { patterns, filter }
    }

    pub fn patterns(&self) -> &str {
        &self.patterns
    }

    /// The label is relative to the open folder, see `relative_label`.
    pub fn hides(&self, label: &str, is_directory: bool) -> bool {
        self.filter.as_ref().is_some_and(|filter| {
            if is_directory { filter.excludes_folder(label) } else { !filter.allows_file(label) }
        })
    }
}

fn exclusion(patterns: &str) -> FileFilter {
    FileFilter { exclude: patterns.to_owned(), ..FileFilter::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(with_file: &str, patterns: &[&str]) -> HidingRule {
        HidingRule {
            with_file: with_file.to_owned(),
            patterns: patterns.iter().map(|&pattern| pattern.to_owned()).collect(),
        }
    }

    #[test]
    fn only_rules_for_this_kind_of_folder_hide_files() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("marker.txt"), "").unwrap();
        let rules = [rule("marker.txt", &["*.meta", "/*.csproj", "/Temp/"]), rule("missing.txt", &["*.cs"])];
        let hidden = HiddenFiles::in_folder(folder.path(), &rules);
        for (label, is_directory) in
            [("a.meta", false), ("Assets/b.cs.meta", false), ("Game.csproj", false), ("Temp", true)]
        {
            assert!(hidden.hides(label, is_directory), "{label}");
        }
        for (label, is_directory) in [("Assets/b.cs", false), ("Tools/Own.csproj", false), ("Assets/Temp", true)] {
            assert!(!hidden.hides(label, is_directory), "{label}");
        }
        assert!(!HiddenFiles::in_folder(folder.path(), &rules[1..]).hides("b.cs", false));
    }

    #[test]
    fn invalid_patterns_are_reported() {
        assert!(rule("a", &["*.meta"]).check().is_ok());
        assert_eq!(rule("a", &["[a"]).check().unwrap_err(), "Invalid file pattern: [a");
    }
}
