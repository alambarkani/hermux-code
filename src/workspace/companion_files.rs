use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Deserialize;

use super::{file_operations, is_in_folder_with};

/// Files that belong to another file or folder, such as `a.png.meta` to `a.png`.
#[derive(Clone, Debug, Deserialize)]
pub struct CompanionRule {
    /// A file that the open folder or one above it has to contain.
    with_file: String,
    /// What follows after the whole name of the other file.
    ending: String,
}

impl CompanionRule {
    pub fn check(&self) -> Result<(), String> {
        let is_ending = !self.ending.is_empty() && !self.ending.contains(['/', '\\']);
        if is_ending { Ok(()) } else { Err(format!("Invalid ending of companion files: \"{}\"", self.ending)) }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Companion {
    pub path: PathBuf,
    ending: String,
}

impl Companion {
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
}

/// The companions that a file or folder has on disk.
pub fn companions_of<'a>(
    path: &Path,
    root: &Path,
    rules: impl IntoIterator<Item = &'a CompanionRule>,
) -> Vec<Companion> {
    let applying = rules.into_iter().filter(|rule| is_in_folder_with(root, &rule.with_file));
    let mut companions: Vec<Companion> = applying
        .map(|rule| Companion { path: with_ending(path, &rule.ending), ending: rule.ending.clone() })
        .filter(|companion| companion.path.is_file())
        .collect();
    companions.dedup();
    companions
}

fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut path: OsString = path.into();
    path.push(ending);
    path.into()
}

#[derive(Debug, PartialEq, Eq)]
pub struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// Renames the item and its companions, or nothing if one of them cannot be renamed. The item comes last.
pub fn rename_together(path: &Path, name: &str, companions: &[Companion]) -> Result<Vec<Move>> {
    let name = name.trim();
    let mut moves: Vec<Move> = Vec::new();
    let renames = companions.iter().map(|companion| (companion.path.as_path(), format!("{name}{}", companion.ending)));
    for (from, name) in renames.chain([(path, name.to_owned())]) {
        match file_operations::rename(from, &name) {
            Ok(to) => moves.push(Move { from: from.to_path_buf(), to }),
            Err(error) => {
                for done in moves.iter().rev() {
                    let _ = std::fs::rename(&done.to, &done.from);
                }
                return Err(error);
            }
        }
    }
    Ok(moves)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn rule() -> CompanionRule {
        CompanionRule { with_file: "marker.txt".to_owned(), ending: ".meta".to_owned() }
    }

    fn folder_with(names: &[&str]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for name in names {
            let path = folder.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, name).unwrap();
        }
        folder
    }

    #[test]
    fn companions_only_exist_in_the_right_kind_of_folder() {
        let folder = folder_with(&["marker.txt", "Assets/a.cs", "Assets/a.cs.meta", "Assets/b.cs"]);
        let assets = folder.path().join("Assets");
        for root in [folder.path(), &assets] {
            let found = companions_of(&assets.join("a.cs"), root, [&rule()]);
            assert_eq!(found.iter().map(Companion::name).collect::<Vec<_>>(), ["a.cs.meta"]);
            assert!(companions_of(&assets.join("b.cs"), root, [&rule()]).is_empty());
        }
        fs::remove_file(folder.path().join("marker.txt")).unwrap();
        assert!(companions_of(&assets.join("a.cs"), folder.path(), [&rule()]).is_empty());
    }

    #[test]
    fn nothing_is_renamed_if_one_part_cannot_be() {
        for taken in ["new.cs", "new.cs.meta"] {
            let folder = folder_with(&["marker.txt", "a.cs", "a.cs.meta", taken]);
            let path = folder.path().join("a.cs");
            let companions = companions_of(&path, folder.path(), [&rule()]);
            let error = rename_together(&path, "new.cs", &companions).unwrap_err();
            assert_eq!(error.to_string(), format!("{taken} already exists"));
            for name in ["a.cs", "a.cs.meta", taken] {
                assert_eq!(fs::read_to_string(folder.path().join(name)).unwrap(), name);
            }
        }
    }

    #[test]
    fn changing_only_the_case_renames_both() {
        let folder = folder_with(&["marker.txt", "a.cs", "a.cs.meta"]);
        let path = folder.path().join("a.cs");
        let companions = companions_of(&path, folder.path(), [&rule()]);
        rename_together(&path, "A.cs", &companions).unwrap();
        let mut names: Vec<_> =
            fs::read_dir(folder.path()).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["A.cs", "A.cs.meta", "marker.txt"]);
    }

    #[test]
    fn endings_cannot_lead_to_other_folders() {
        assert!(rule().check().is_ok());
        for ending in ["", "/../a", "\\a"] {
            assert!(CompanionRule { ending: ending.to_owned(), ..rule() }.check().is_err(), "{ending}");
        }
    }
}
