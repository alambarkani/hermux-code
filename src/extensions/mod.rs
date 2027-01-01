//! Extensions are folders with an `extension.ron`, which says what they add to the editor.

pub mod background_program;
pub mod documents;
mod editor_requirement;
mod known_fields;
mod manifest;
pub mod marketplace;
pub mod settings;

use std::fs;
use std::path::{Path, PathBuf};

use semver::Version;

use crate::language::lsp::ServerConfig;
use crate::workspace::companion_files::CompanionRule;
use crate::workspace::hidden_files::HidingRule;
use background_program::ProgramConfig;
use settings::{ExtensionSettings, SettingDefinition};

const MANIFEST_NAME: &str = "extension.ron";

#[derive(Clone, Debug)]
pub struct Extension {
    pub name: String,
    /// Only needed for updates from the marketplace.
    pub version: Option<Version>,
    /// Empty if the extension does not describe itself.
    pub description: String,
    pub manifest_path: PathBuf,
    /// The folder is a link to where the extension is developed.
    pub is_linked: bool,
    pub language_servers: Vec<ServerConfig>,
    pub background_programs: Vec<ProgramConfig>,
    pub settings: Vec<SettingDefinition>,
    pub hidden_files: Vec<HidingRule>,
    pub companion_files: Vec<CompanionRule>,
    /// What was ignored in the manifest, for whoever develops the extension.
    pub notes: Vec<String>,
}

impl Extension {
    pub fn folder(&self) -> &Path {
        self.manifest_path.parent().unwrap_or(Path::new(""))
    }

    /// The same as the id in the marketplace.
    pub fn folder_name(&self) -> String {
        folder_name(&self.manifest_path)
    }

    /// The language servers with the settings of the user.
    pub fn configured_servers(&self, settings: &ExtensionSettings) -> Vec<ServerConfig> {
        let configure = |server: &ServerConfig| ServerConfig {
            settings: settings.apply(&self.folder_name(), &self.settings, &server.settings),
            ..server.clone()
        };
        self.language_servers.iter().map(configure).collect()
    }

    /// The background programs with the settings of the user.
    pub fn configured_programs(&self, settings: &ExtensionSettings) -> Vec<ProgramConfig> {
        let configure = |program: &ProgramConfig| ProgramConfig {
            settings: settings.apply(&self.folder_name(), &self.settings, &program.settings),
            ..program.clone()
        };
        self.background_programs.iter().map(configure).collect()
    }
}

#[derive(Clone, Debug)]
pub struct BrokenExtension {
    pub manifest_path: PathBuf,
    pub error: String,
}

impl BrokenExtension {
    /// The name in the manifest may be what could not be read.
    pub fn folder_name(&self) -> String {
        folder_name(&self.manifest_path)
    }
}

fn folder_name(manifest_path: &Path) -> String {
    let folder = manifest_path.parent().and_then(Path::file_name);
    folder.unwrap_or_default().to_string_lossy().into_owned()
}

/// Whether a folder is a symbolic link or a junction.
fn is_link(folder: &Path) -> bool {
    fs::symlink_metadata(folder).is_ok_and(|metadata| metadata.is_symlink())
}

/// Everything found in the extensions folder.
#[derive(Debug, Default)]
pub struct LoadedExtensions {
    pub extensions: Vec<Extension>,
    pub broken: Vec<BrokenExtension>,
}

impl LoadedExtensions {
    pub fn is_empty(&self) -> bool {
        self.extensions.is_empty() && self.broken.is_empty()
    }

    pub fn find(&self, folder_name: &str) -> Option<&Extension> {
        self.extensions.iter().find(|extension| extension.folder_name() == folder_name)
    }

    /// Whether the folder is taken, even if by something that could not be loaded.
    pub fn contains(&self, folder_name: &str) -> bool {
        self.find(folder_name).is_some() || self.broken.iter().any(|broken| broken.folder_name() == folder_name)
    }
}

/// Whether the extensions folder has an extension with this folder name, even a broken one.
pub fn has_extension(extensions_folder: &Path, folder_name: &str) -> bool {
    extensions_folder.join(folder_name).join(MANIFEST_NAME).is_file()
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
            Err(error) => loaded.broken.push(BrokenExtension { error: error.to_string(), manifest_path: path }),
        }
    }
    loaded
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::language::tokens::TokenKind;
    use serde_json::json;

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
            r#"(name: "Rust", language_servers: [(command: "ra", languages: {"Rust": "rust"})])"#,
        );
        write_extension(folder.path(), "empty", r#"(name: "Empty", version: "1.0.0", background_programs: [(command: "bin/x", settings: {"a": 1})])"#);
        write_extension(folder.path(), "broken", "{");
        write_extension(
            folder.path(),
            "typo",
            r#"(version: "1.0.0")"#,
        );
        fs::create_dir(folder.path().join("no-manifest")).unwrap();
        let loaded = load_extensions(folder.path());
        let names: Vec<_> = loaded.extensions.iter().map(|extension| extension.name.as_str()).collect();
        assert_eq!(names, ["Empty", "Rust"]);
        assert_eq!(loaded.extensions[0].version, Some(Version::new(1, 0, 0)));
        let program = &loaded.extensions[0].background_programs[0];
        assert_eq!((program.command.as_str(), &program.settings), ("bin/x", &json!({"a": 1})));
        assert_eq!((&loaded.extensions[1].version, loaded.extensions[1].is_linked), (&None, false));
        let server = &loaded.extensions[1].language_servers[0];
        assert_eq!((server.command.as_str(), server.languages["Rust"].as_str()), ("ra", "rust"));
        assert_eq!(server.extension_folder, folder.path().join("rust"));
        let broken: Vec<_> = loaded.broken.iter().map(BrokenExtension::folder_name).collect();
        assert_eq!(broken, ["broken", "typo"]);
        assert!(loaded.broken[1].error.contains("name"), "{:?}", loaded.broken);
    }

    #[test]
    fn extensions_for_a_newer_editor_say_so_even_if_their_manifest_is_unknown() {
        let folder = tempfile::tempdir().unwrap();
        write_extension(folder.path(), "future", r#"(name: ["?"], minimum_editor_version: "999.0.0")"#);
        write_extension(folder.path(), "old", r#"(name: "Old", minimum_editor_version: "0.1.0")"#);
        write_extension(folder.path(), "typo", r#"(name: "Typo", minimum_editor_version: "1")"#);
        let loaded = load_extensions(folder.path());
        assert_eq!(loaded.extensions[0].name, "Old");
        assert!(loaded.broken[0].error.contains("needs HermuxCode 999.0.0"), "{:?}", loaded.broken);
        assert_eq!(loaded.broken[1].folder_name(), "typo");
    }

    #[test]
    fn what_the_editor_does_not_know_is_noted_and_ignored() {
        let folder = tempfile::tempdir().unwrap();
        let manifest = r#"(
            name: "Future",
            themes: ["a"],
            language_servers: [(
                command: "x",
                languages: {"Rust": "rust", "Future Language": "future"},
                token_kinds: {"generic": "typeParameter", "other": "futureKind"},
            )],
        )"#;
        write_extension(folder.path(), "future", manifest);
        let extension = &load_extensions(folder.path()).extensions[0];
        let server = &extension.language_servers[0];
        assert_eq!(server.languages.keys().collect::<Vec<_>>(), ["Rust"]);
        assert_eq!(server.token_kinds, HashMap::from([("generic".to_owned(), TokenKind::TypeParameter)]));
        let notes = extension.notes.join("\n");
        assert_eq!(extension.notes.len(), 3, "{notes}");
        for name in ["themes", "Future Language", "futureKind"] {
            assert!(notes.contains(&format!("\"{name}\"")), "{notes}");
        }
    }

    /// Extensions name these languages and token kinds. They have to stay throughout 1.x.
    #[test]
    fn promised_names_are_still_known() {
        let languages = crate::editor::highlighter::syntax_names();
        for name in include_str!("promised_languages.txt").lines() {
            assert!(languages.contains(&name), "{name} is missing");
        }
        for name in include_str!("promised_token_kinds.txt").lines() {
            assert!(TokenKind::from_name(name).is_some(), "{name} is missing");
        }
    }

    #[test]
    fn a_manifest_with_every_promised_field_is_read() {
        let folder = tempfile::tempdir().unwrap();
        write_extension(folder.path(), "full", include_str!("promised_manifest.ron"));
        let loaded = load_extensions(folder.path());
        assert!(loaded.broken.is_empty(), "{:?}", loaded.broken);
        let extension = &loaded.extensions[0];
        assert!(extension.notes.is_empty(), "{:?}", extension.notes);
        assert_eq!((extension.name.as_str(), extension.description.as_str()), ("Full", "Uses every field"));
        assert_eq!(extension.version, Some(Version::new(1, 2, 3)));
        let server = &extension.language_servers[0];
        assert_eq!((server.command.as_str(), &server.arguments[..]), ("bin/server", &["--stdio".to_owned()][..]));
        assert_eq!((server.languages["Go"].as_str(), server.token_kinds["own"]), ("go", TokenKind::Keyword));
        assert_eq!((&server.initialization_options, &server.settings), (&json!({"a": 1}), &json!({"b": 2})));
        let program = &extension.background_programs[0];
        assert_eq!((program.command.as_str(), &program.arguments[..]), ("bin/program", &["--quiet".to_owned()][..]));
        assert_eq!(program.settings, json!({"c": 3}));
        let setting = &extension.settings[0];
        assert_eq!((setting.key.as_str(), setting.title.as_str()), ("size", "Size"));
        assert_eq!((setting.description.as_str(), &setting.default), ("How large", &json!("small")));
        assert_eq!((setting.choices[1].value.as_str(), setting.choices[1].label.as_str()), ("large", "Large"));
    }

    #[test]
    fn environment_variables_can_name_files_of_the_extension() {
        let folder = tempfile::tempdir().unwrap();
        write_extension(
            folder.path(),
            "csharp",
            r#"(name: "C#", language_servers: [(
                command: "server", languages: {}, environment: {"RULES": "{extension}/rules.props", "MODE": "fast"},
            )])"#,
        );
        let environment = load_extensions(folder.path()).extensions.remove(0).language_servers.remove(0).environment;
        assert_eq!(environment["MODE"], "fast");
        assert_eq!(Path::new(&environment["RULES"]), folder.path().join("csharp/rules.props"));
    }

    #[test]
    fn options_for_the_server_keep_their_names_and_types() {
        let folder = tempfile::tempdir().unwrap();
        write_extension(
            folder.path(),
            "rust",
            r#"(
                name: "Rust",
                // Comments and trailing commas are allowed.
                language_servers: [(
                    command: "ra",
                    languages: {"Rust": "rust"},
                    initialization_options: {"checkOnSave": false, "cargo": {"features": ["a", "b"]}, "limit": 3},
                    settings: {"ra": {"target": None}},
                )],
            )"#,
        );
        let loaded = load_extensions(folder.path());
        assert!(loaded.broken.is_empty(), "{:?}", loaded.broken);
        let server = &loaded.extensions[0].language_servers[0];
        let options = json!({"checkOnSave": false, "cargo": {"features": ["a", "b"]}, "limit": 3});
        assert_eq!(server.initialization_options, options);
        assert_eq!(server.settings, json!({"ra": {"target": null}}));
    }

    #[test]
    fn a_missing_folder_has_no_extensions() {
        assert!(load_extensions(Path::new("does/not/exist")).is_empty());
    }
}
