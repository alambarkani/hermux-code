use std::collections::HashMap;
use std::fs;
use std::path::Path;

use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::Value;

use super::Extension;
use crate::editor::highlighter::syntax_names;
use crate::language::lsp::ServerConfig;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    language_servers: Vec<ServerManifest>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ServerManifest {
    command: String,
    #[serde(default)]
    arguments: Vec<String>,
    /// From the names in the language picker to the identifiers that the server knows.
    languages: HashMap<String, String>,
    #[serde(default)]
    initialization_options: Value,
    #[serde(default)]
    settings: Value,
}

pub fn load(path: &Path) -> Result<Extension> {
    let manifest: Manifest = serde_json::from_str(&fs::read_to_string(path)?)?;
    let known_languages = syntax_names();
    let used_languages = manifest.language_servers.iter().flat_map(|server| server.languages.keys());
    for language in used_languages {
        if !known_languages.contains(&language.as_str()) {
            bail!("unknown language \"{language}\". Use the names shown by \"Change Language Mode\".");
        }
    }
    let folder = path.parent().unwrap_or(Path::new(""));
    let language_servers = manifest
        .language_servers
        .into_iter()
        .map(|server| ServerConfig {
            command: server.command,
            arguments: server.arguments,
            languages: server.languages,
            initialization_options: server.initialization_options,
            settings: server.settings,
            extension_folder: folder.to_path_buf(),
        })
        .collect();
    Ok(Extension {
        name: manifest.name,
        description: manifest.description,
        manifest_path: path.to_path_buf(),
        language_servers,
    })
}
