use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::document::Component;

/// The system that releases are built for.
const TARGET: &str = "x86_64-pc-windows-msvc";
const EDITOR: &str = "hermux-code";

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Library>,
}

#[derive(Deserialize)]
pub struct Library {
    pub name: String,
    version: String,
    pub license: Option<String>,
    authors: Vec<String>,
    manifest_path: PathBuf,
}

impl Library {
    pub fn folder(&self) -> &Path {
        self.manifest_path.parent().unwrap_or(&self.manifest_path)
    }

    pub fn into_component(self, texts: Vec<String>) -> Component {
        Component {
            source: format!("https://crates.io/crates/{}/{}", self.name, self.version),
            name: format!("{} {}", self.name, self.version),
            license: self.license.unwrap_or_default(),
            authors: self.authors.iter().map(|author| without_address(author)).collect(),
            texts,
        }
    }
}

fn without_address(author: &str) -> String {
    author.split('<').next().unwrap_or_default().trim().to_owned()
}

/// Leaves out what is only used for building and testing.
pub fn linked_into_the_editor(repository: &Path) -> Result<Vec<Library>> {
    let tree_arguments = ["tree", "--locked", "--package", EDITOR, "--target", TARGET];
    let format_arguments = ["--edges", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}"];
    let tree = cargo(repository, &[&tree_arguments[..], &format_arguments].concat())?;
    let linked: BTreeSet<(&str, &str)> = tree.lines().filter_map(name_and_version).collect();

    let metadata = cargo(repository, &["metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET])?;
    let mut libraries = serde_json::from_str::<Metadata>(&metadata)?.packages;
    libraries.retain(|library| linked.contains(&(&library.name, &library.version)));
    if libraries.len() != linked.len() {
        bail!("Cargo lists {} linked libraries, but describes {}.", linked.len(), libraries.len());
    }
    libraries.retain(|library| library.name != EDITOR);
    libraries.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(libraries)
}

/// Reads lines such as `regex v1.12.2 (*)`.
fn name_and_version(line: &str) -> Option<(&str, &str)> {
    let mut words = line.split(' ');
    Some((words.next()?, words.next()?.strip_prefix('v')?))
}

fn cargo(folder: &Path, arguments: &[&str]) -> Result<String> {
    let program = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let output = Command::new(program).current_dir(folder).args(arguments).output().context("Cargo did not start")?;
    if !output.status.success() {
        bail!("cargo {} failed: {}", arguments[0], String::from_utf8_lossy(&output.stderr));
    }
    Ok(String::from_utf8(output.stdout)?)
}
