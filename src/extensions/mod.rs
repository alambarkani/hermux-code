//! Extensions are folders with an `extension.json`, which says what they add to the editor.

mod manifest;

use std::fs;
use std::path::{Path, PathBuf};

use crate::language::lsp::ServerConfig;

const MANIFEST_NAME: &str = "extension.json";

#[derive(Clone, Debug)]
pub struct Extension {
    pub name: String,
    pub language_servers: Vec<ServerConfig>,
}

/// Everything found in the extensions folder. Broken extensions become problems to show.
#[derive(Debug, Default)]
pub struct LoadedExtensions {
    pub extensions: Vec<Extension>,
    pub problems: Vec<String>,
}

/// Loads every extension in alphabetical order of their folders. A missing folder has none.
pub fn load_extensions(folder: &Path) -> LoadedExtensions {
    let mut loaded = LoadedExtensions::default();
    let mut manifests: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path().join(MANIFEST_NAME)))
        .filter(|manifest| manifest.is_file())
        .collect();
    manifests.sort();
    for path in manifests {
        match manifest::load(&path) {
            Ok(extension) => loaded.extensions.push(extension),
            Err(error) => loaded.problems.push(format!("{} could not be loaded: {error}", path.display())),
        }
    }
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_extension(folder: &Path, name: &str, manifest: &str) {
        let extension = folder.join(name);
        fs::create_dir_all(&extension).unwrap();
        fs::write(extension.join(MANIFEST_NAME), manifest).unwrap();
    }

    #[test]
    fn extensions_are_loaded_in_order_and_broken_ones_reported() {
        let folder = tempfile::tempdir().unwrap();
        write_extension(
            folder.path(),
            "rust",
            r#"{"name": "Rust", "languageServers": [{"command": "ra", "languages": {"Rust": "rust"}}]}"#,
        );
        write_extension(folder.path(), "empty", r#"{"name": "Empty", "version": "1.0"}"#);
        write_extension(folder.path(), "broken", "{");
        write_extension(
            folder.path(),
            "typo",
            r#"{"name": "Typo", "languageServers": [{"command": "x", "languages": {"rust": "rust"}}]}"#,
        );
        fs::create_dir(folder.path().join("no-manifest")).unwrap();
        let loaded = load_extensions(folder.path());
        let names: Vec<_> = loaded.extensions.iter().map(|extension| extension.name.as_str()).collect();
        assert_eq!(names, ["Empty", "Rust"]);
        let server = &loaded.extensions[1].language_servers[0];
        assert_eq!((server.command.as_str(), server.languages["Rust"].as_str()), ("ra", "rust"));
        assert_eq!(server.extension_folder, folder.path().join("rust"));
        assert_eq!(loaded.problems.len(), 2);
        assert!(loaded.problems[1].contains("unknown language \"rust\""), "{:?}", loaded.problems);
    }

    #[test]
    fn a_missing_folder_has_no_extensions() {
        let loaded = load_extensions(Path::new("does/not/exist"));
        assert!(loaded.extensions.is_empty() && loaded.problems.is_empty());
    }
}
