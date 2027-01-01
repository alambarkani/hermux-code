use std::collections::HashMap;
use std::fs;
use std::path::Path;

use anyhow::{Error, Result, bail};
use semver::Version;
use serde::Deserialize;
use serde_json::Value;

use super::background_program::ProgramConfig;
use super::editor_requirement::{self, plain_version};
use super::known_fields::unknown_fields;
use super::settings::SettingDefinition;
use super::{Extension, is_link};
use crate::editor::highlighter::syntax_names;
use crate::language::lsp::ServerConfig;
use crate::language::tokens::TokenKind;
use crate::workspace::companion_files::CompanionRule;
use crate::workspace::hidden_files::HidingRule;

/// Stands for the folder of the extension in environment variables.
const EXTENSION_FOLDER: &str = "{extension}";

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
    #[serde(default)]
    hidden_files: Vec<HidingRule>,
    #[serde(default)]
    companion_files: Vec<CompanionRule>,
}

#[derive(Deserialize)]
struct ServerManifest {
    command: String,
    #[serde(default)]
    arguments: Vec<String>,
    #[serde(default)]
    environment: HashMap<String, String>,
    /// From the names in the language picker to the identifiers that the server knows.
    languages: HashMap<String, String>,
    /// From the names that the server has for its token types to those of the editor.
    #[serde(default)]
    token_kinds: HashMap<String, String>,
    #[serde(default)]
    initialization_options: Value,
    #[serde(default)]
    settings: Value,
    #[serde(default)]
    is_supplement: bool,
}

#[derive(Deserialize)]
struct ProgramManifest {
    command: String,
    #[serde(default)]
    arguments: Vec<String>,
    #[serde(default)]
    settings: Value,
}

fn with_folder(environment: HashMap<String, String>, folder: &Path) -> HashMap<String, String> {
    let folder = folder.to_string_lossy();
    environment.into_iter().map(|(name, value)| (name, value.replace(EXTENSION_FOLDER, &folder))).collect()
}

pub fn load(path: &Path) -> Result<Extension> {
    let text = fs::read_to_string(path)?;
    let requirement: Requirement = ron::from_str(&text)?;
    if let Some(obstacle) = editor_requirement::obstacle(requirement.minimum_editor_version.as_ref()) {
        bail!(obstacle);
    }
    let manifest: Manifest = ron::from_str(&text)?;
    let unknown = unknown_fields(&ron::from_str(&text)?);
    let mut notes: Vec<String> = unknown.iter().map(|field| format!("It has an unknown field \"{field}\".")).collect();
    for setting in &manifest.settings {
        setting.check().map_err(Error::msg)?;
    }
    for rule in &manifest.hidden_files {
        rule.check().map_err(Error::msg)?;
    }
    for rule in &manifest.companion_files {
        rule.check().map_err(Error::msg)?;
    }
    let folder = path.parent().unwrap_or(Path::new(""));
    let language_servers = manifest
        .language_servers
        .into_iter()
        .map(|server| ServerConfig {
            name: manifest.name.clone(),
            command: server.command,
            arguments: server.arguments,
            environment: with_folder(server.environment, folder),
            languages: known_languages(server.languages, &mut notes),
            token_kinds: known_token_kinds(server.token_kinds, &mut notes),
            initialization_options: server.initialization_options,
            settings: server.settings,
            is_supplement: server.is_supplement,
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
        hidden_files: manifest.hidden_files,
        companion_files: manifest.companion_files,
        notes,
    })
}

/// Newer versions of the editor can know more languages, and the rest of the extension still works.
fn known_languages(mut languages: HashMap<String, String>, notes: &mut Vec<String>) -> HashMap<String, String> {
    let known = syntax_names();
    languages.retain(|language, _| {
        let is_known = known.contains(&language.as_str());
        if !is_known {
            notes.push(format!(
                "It has an unknown language \"{language}\". Use the names shown by \"Change Language Mode\"."
            ));
        }
        is_known
    });
    languages
}

fn known_token_kinds(names: HashMap<String, String>, notes: &mut Vec<String>) -> HashMap<String, TokenKind> {
    let mut kinds = HashMap::new();
    for (token_type, name) in names {
        match TokenKind::from_name(&name) {
            Some(kind) => {
                kinds.insert(token_type, kind);
            }
            None => notes.push(format!(
                "It has an unknown token kind \"{name}\". Use one of: {}.",
                TokenKind::names().collect::<Vec<_>>().join(", ")
            )),
        }
    }
    kinds
}
