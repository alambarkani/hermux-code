use std::collections::HashMap;
use std::fs;
use std::path::Path;

use anyhow::{Error, Result, bail};
use semver::Version;
use serde::Deserialize;
use serde_json::Value;

use super::background_program::ProgramConfig;
use super::editor_requirement::{self, plain_version};
use super::settings::SettingDefinition;
use super::{Extension, is_link};
use crate::editor::highlighter::syntax_names;
use crate::language::lsp::ServerConfig;
use crate::language::tokens::TokenKind;

/// Read on its own first, because a newer editor may know manifests that this one cannot read.
#[derive(Deserialize)]
struct Requirement {
    #[serde(default, deserialize_with = "plain_version")]
    minimum_editor_version: Option<Version>,
}

#[derive(Deserialize)]
struct Manifest {
    name: String,
    #[serde(default, deserialize_with = "plain_version")]
    version: Option<Version>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    language_servers: Vec<ServerManifest>,
    #[serde(default)]
    background_programs: Vec<ProgramManifest>,
    #[serde(default)]
    settings: Vec<SettingDefinition>,
}

#[derive(Deserialize)]
struct ServerManifest {
    command: String,
    #[serde(default)]
    arguments: Vec<String>,
    /// From the names in the language picker to the identifiers that the server knows.
    languages: HashMap<String, String>,
    /// From the names that the server has for its token types to those of the editor.
    #[serde(default)]
    token_kinds: HashMap<String, TokenKind>,
    #[serde(default)]
    initialization_options: Value,
    #[serde(default)]
    settings: Value,
}

#[derive(Deserialize)]
struct ProgramManifest {
    command: String,
    #[serde(default)]
    arguments: Vec<String>,
    #[serde(default)]
    settings: Value,
}

pub fn load(path: &Path) -> Result<Extension> {
    let text = fs::read_to_string(path)?;
    let requirement: Requirement = ron::from_str(&text)?;
    if let Some(obstacle) = editor_requirement::obstacle(requirement.minimum_editor_version.as_ref()) {
        bail!(obstacle);
    }
    let manifest: Manifest = ron::from_str(&text)?;
    let known_languages = syntax_names();
    let used_languages = manifest.language_servers.iter().flat_map(|server| server.languages.keys());
    for language in used_languages {
        if !known_languages.contains(&language.as_str()) {
            bail!("unknown language \"{language}\". Use the names shown by \"Change Language Mode\".");
        }
    }
    for setting in &manifest.settings {
        setting.check().map_err(Error::msg)?;
    }
    let folder = path.parent().unwrap_or(Path::new(""));
    let language_servers = manifest
        .language_servers
        .into_iter()
        .map(|server| ServerConfig {
            command: server.command,
            arguments: server.arguments,
            languages: server.languages,
            token_kinds: server.token_kinds,
            initialization_options: server.initialization_options,
            settings: server.settings,
            extension_folder: folder.to_path_buf(),
        })
        .collect();
    let background_programs = manifest
        .background_programs
        .into_iter()
        .map(|program| ProgramConfig {
            command: program.command,
            arguments: program.arguments,
            settings: program.settings,
            extension_folder: folder.to_path_buf(),
        })
        .collect();
    Ok(Extension {
        name: manifest.name,
        version: manifest.version,
        is_linked: is_link(folder),
        description: manifest.description,
        manifest_path: path.to_path_buf(),
        language_servers,
        background_programs,
        settings: manifest.settings,
    })
}
