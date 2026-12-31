//! Extensions can need an editor that is newer than this one.

use semver::Version;
use serde::{Deserialize, Deserializer};

/// Why this version of the editor is too old for an extension, if it is.
pub fn obstacle(minimum_editor_version: Option<&Version>) -> Option<String> {
    let current = Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo only accepts valid versions");
    let minimum = minimum_editor_version.filter(|minimum| **minimum > current)?;
    Some(format!("It needs HermuxCode {minimum} or newer. This is version {current}."))
}

/// RON would otherwise ask for `Some("1.0.0")`.
pub fn plain_version<'a, D: Deserializer<'a>>(deserializer: D) -> Result<Option<Version>, D::Error> {
    Version::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_versions_are_an_obstacle() {
        let current = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        assert_eq!(obstacle(None), None);
        assert_eq!(obstacle(Some(&current)), None);
        assert_eq!(obstacle(Some(&Version::new(0, 1, 0))), None);
        let newer = Version::new(current.major, current.minor, current.patch + 1);
        assert!(obstacle(Some(&newer)).unwrap().contains(&format!("HermuxCode {newer} or newer")));
    }
}
