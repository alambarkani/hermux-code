use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::hidden_files::HiddenFiles;
use super::relative_label;

/// Folders that only hold version control data, hidden as in VS Code.
const HIDDEN_NAMES: [&str; 4] = [".git", ".svn", ".hg", ".DS_Store"];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    path: PathBuf,
    name: String,
    is_directory: bool,
}

/// One visible line of the explorer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub path: PathBuf,
    pub name: String,
    pub is_directory: bool,
    pub is_expanded: bool,
    pub depth: usize,
}

/// The explorer's folders. Reads a folder from disk only once it is opened.
pub struct FileTree {
    root: PathBuf,
    expanded: HashSet<PathBuf>,
    children: HashMap<PathBuf, Vec<Entry>>,
    rows: Option<Vec<TreeRow>>,
    hidden: HiddenFiles,
}

impl FileTree {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            expanded: HashSet::new(),
            children: HashMap::new(),
            rows: None,
            hidden: HiddenFiles::default(),
        }
    }

    pub fn hide(&mut self, hidden: HiddenFiles) {
        self.hidden = hidden;
        self.refresh();
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn toggle(&mut self, directory: &Path) {
        if !self.expanded.remove(directory) {
            self.expanded.insert(directory.to_path_buf());
        }
        self.rows = None;
    }

    pub fn expand(&mut self, directory: &Path) {
        if self.expanded.insert(directory.to_path_buf()) {
            self.rows = None;
        }
    }

    pub fn collapse_all(&mut self) {
        self.expanded.clear();
        self.rows = None;
    }

    /// Opens every folder above a path so its row becomes visible.
    pub fn reveal(&mut self, path: &Path) {
        let root = self.root.clone();
        for ancestor in path.ancestors().skip(1) {
            if ancestor == root || !ancestor.starts_with(&root) {
                break;
            }
            self.expand(ancestor);
        }
    }

    /// Forgets what was read so the next frame shows the current files.
    pub fn refresh(&mut self) {
        self.children.clear();
        self.rows = None;
    }

    pub fn rows(&mut self) -> &[TreeRow] {
        if self.rows.is_none() {
            let mut rows = Vec::new();
            let root = self.root.clone();
            self.collect_rows(&root, 0, &mut rows);
            self.rows = Some(rows);
        }
        self.rows.as_deref().unwrap_or_default()
    }

    fn collect_rows(&mut self, directory: &Path, depth: usize, rows: &mut Vec<TreeRow>) {
        let entries = self
            .children
            .entry(directory.to_path_buf())
            .or_insert_with(|| {
                let mut entries = read_directory(directory);
                entries.retain(|entry| {
                    !self.hidden.hides(&relative_label(Some(&self.root), &entry.path), entry.is_directory)
                });
                entries
            })
            .clone();
        for entry in entries {
            let is_expanded = entry.is_directory && self.expanded.contains(&entry.path);
            let path = entry.path.clone();
            rows.push(TreeRow {
                path: entry.path,
                name: entry.name,
                is_directory: entry.is_directory,
                is_expanded,
                depth,
            });
            if is_expanded {
                self.collect_rows(&path, depth + 1, rows);
            }
        }
    }
}

fn read_directory(directory: &Path) -> Vec<Entry> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = entries
        .flatten()
        .map(|entry| Entry {
            name: entry.file_name().to_string_lossy().into_owned(),
            is_directory: entry.path().is_dir(),
            path: entry.path(),
        })
        .filter(|entry| !HIDDEN_NAMES.contains(&entry.name.as_str()))
        .collect();
    entries.sort_by(|first, second| {
        second
            .is_directory
            .cmp(&first.is_directory)
            .then_with(|| compare_names(&first.name, &second.name))
    });
    entries
}

/// Compares names ignoring case and by number value, so `file2` comes before `file10`.
fn compare_names(first: &str, second: &str) -> Ordering {
    let mut left = first.chars().peekable();
    let mut right = second.chars().peekable();
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return first.cmp(second),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(a), Some(b)) if a.is_ascii_digit() && b.is_ascii_digit() => {
                let ordering = take_number(&mut left).cmp(&take_number(&mut right));
                if ordering.is_ne() {
                    return ordering;
                }
            }
            (Some(a), Some(b)) => {
                let ordering = a.to_lowercase().cmp(b.to_lowercase());
                if ordering.is_ne() {
                    return ordering;
                }
                left.next();
                right.next();
            }
        }
    }
}

fn take_number(characters: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u128 {
    let mut value = 0u128;
    while let Some(digit) = characters.peek().and_then(|character| character.to_digit(10)) {
        value = value.saturating_mul(10).saturating_add(digit.into());
        characters.next();
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_come_first_and_numbers_sort_by_value() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["file10.txt", "file2.txt", "Alpha.txt"] {
            fs::write(folder.path().join(name), "").unwrap();
        }
        for name in ["zeta", ".git"] {
            fs::create_dir(folder.path().join(name)).unwrap();
        }
        fs::write(folder.path().join("zeta").join("inner.txt"), "").unwrap();
        let mut tree = FileTree::new(folder.path().to_path_buf());
        tree.reveal(&folder.path().join("zeta").join("inner.txt"));
        let rows: Vec<_> = tree
            .rows()
            .iter()
            .map(|row| (row.name.as_str(), row.depth))
            .collect();
        assert_eq!(
            rows,
            [
                ("zeta", 0),
                ("inner.txt", 1),
                ("Alpha.txt", 0),
                ("file2.txt", 0),
                ("file10.txt", 0)
            ]
        );
    }
}
