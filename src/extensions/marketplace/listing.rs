use semver::Version;
use serde::Deserialize;

use crate::extensions::MANIFEST_NAME;
use crate::extensions::editor_requirement::{self, plain_version};

/// An extension that the marketplace offers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ListedExtension {
    /// Name of its folder, in the marketplace as well as once installed.
    pub id: String,
    pub version: Version,
    #[serde(default, deserialize_with = "plain_version")]
    minimum_editor_version: Option<Version>,
    pub name: String,
    pub description: String,
    pub files: Vec<ListedFile>,
}

impl ListedExtension {
    /// Why this version of the editor cannot use it, if so.
    pub fn obstacle(&self) -> Option<String> {
        editor_requirement::obstacle(self.minimum_editor_version.as_ref())
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ListedFile {
    /// Inside of the extension's folder, with forward slashes.
    pub path: String,
    pub sha256: String,
}

#[derive(Deserialize)]
struct Listing {
    extensions: Vec<ListedExtension>,
}

/// Reads `marketplace.ron`. Its names end up in paths, so they must not lead anywhere else.
pub fn parse(text: &str) -> Result<Vec<ListedExtension>, String> {
    let listing: Listing = ron::from_str(text).map_err(|error| format!("The list is broken: {error}"))?;
    for extension in &listing.extensions {
        let has_manifest = extension.files.iter().any(|file| file.path == MANIFEST_NAME);
        let has_valid_paths = extension.files.iter().all(|file| file.path.split('/').all(is_valid_name));
        if !is_valid_name(&extension.id) || !has_manifest || !has_valid_paths {
            return Err(format!("The list describes \"{}\" in an invalid way.", extension.id));
        }
    }
    Ok(listing.extensions)
}

fn is_valid_name(name: &str) -> bool {
    let has_known_characters = name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    !name.is_empty() && has_known_characters && !name.starts_with('.') && !name.ends_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(id: &str, path: &str) -> String {
        format!(
            r#"(extensions: [(id: "{id}", version: "1.0.0", name: "X", description: "", files: [
                (path: "extension.ron", sha256: ""), (path: "{path}", sha256: ""),
            ])])"#
        )
    }

    #[test]
    fn names_cannot_lead_out_of_the_extension() {
        assert_eq!(parse(&listing("go-tools", "bin/server.exe")).unwrap()[0].id, "go-tools");
        for id in ["", "..", "a/b", "C:", ".hidden"] {
            assert!(parse(&listing(id, "a")).is_err(), "{id}");
        }
        for path in ["", "../a", "/a", "a//b", "a/../../b", r"..\\a", "C:/a", "a.", "a b"] {
            assert!(parse(&listing("x", path)).is_err(), "{path}");
        }
        assert!(parse(&listing("x", "a").replace("extension.ron", "other.ron")).is_err());
    }
}
