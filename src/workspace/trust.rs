use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Which folders may run their own programs, as the user has decided.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderTrust {
    folders: Vec<Decision>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Decision {
    path: PathBuf,
    is_trusted: bool,
}

impl FolderTrust {
    /// A decision also counts for everything inside of the folder, unless there is a closer one.
    /// Returns nothing if the user was never asked.
    pub fn decision(&self, path: &Path) -> Option<bool> {
        // Such a path can leave the folder that it starts with.
        if path.components().any(|component| component == Component::ParentDir) {
            return None;
        }
        let path = comparable(path);
        let covering = self.folders.iter().map(|folder| (comparable(&folder.path), folder.is_trusted));
        covering
            .filter(|(folder, _)| path.starts_with(folder.as_str()))
            .max_by_key(|(folder, _)| folder.len())
            .map(|(_, is_trusted)| is_trusted)
    }

    pub fn decide(&mut self, path: &Path, is_trusted: bool) {
        self.folders.retain(|folder| comparable(&folder.path) != comparable(path));
        self.folders.push(Decision { path: path.to_path_buf(), is_trusted });
    }
}

/// Ends with a separator, so that `C:\app` does not cover `C:\app-other`.
fn comparable(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        format!("{}\\", text.replace('/', "\\").to_lowercase().trim_end_matches('\\'))
    } else {
        format!("{}/", text.trim_end_matches('/'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_decision_counts_for_everything_inside() {
        let mut trust = FolderTrust::default();
        let decision = |trust: &FolderTrust, path: &str| trust.decision(Path::new(path));
        trust.decide(Path::new("C:/code"), true);
        trust.decide(Path::new("C:/code/downloads"), false);
        assert_eq!(decision(&trust, "C:/code"), Some(true));
        assert_eq!(decision(&trust, "C:/code/app/main.rs"), Some(true));
        assert_eq!(decision(&trust, "C:/code/downloads/app"), Some(false));
        assert_eq!(decision(&trust, "C:/code-other"), None);
        assert_eq!(decision(&trust, "C:/"), None);
        assert_eq!(decision(&trust, "C:/code/../other"), None);
        trust.decide(Path::new("C:/code/downloads/"), true);
        assert_eq!(decision(&trust, "C:/code/downloads/app"), Some(true));
        assert_eq!(trust.folders.len(), 2);
    }

    #[test]
    #[cfg(windows)]
    fn the_spelling_of_windows_paths_does_not_matter() {
        let mut trust = FolderTrust::default();
        trust.decide(Path::new("C:\\Code"), false);
        assert_eq!(trust.decision(Path::new("c:/code/App")), Some(false));
        trust.decide(Path::new("D:\\"), true);
        assert_eq!(trust.decision(Path::new("D:\\app")), Some(true));
    }
}
