//! Writes the licenses of everything that the program contains into THIRD-PARTY-NOTICES.txt.

mod bundled_files;
mod document;
mod libraries;
mod license_files;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use document::Document;

fn main() -> Result<()> {
    let file = notices_file();
    std::fs::write(&file, notices()?).with_context(|| format!("{} could not be written", file.display()))?;
    println!("Updated THIRD-PARTY-NOTICES.txt.");
    Ok(())
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn notices_file() -> PathBuf {
    repository().join("THIRD-PARTY-NOTICES.txt")
}

fn notices() -> Result<String> {
    let mut document = Document::default();
    for component in bundled_files::components(&repository())? {
        document.add(component);
    }
    for library in libraries::linked_into_the_editor(&repository())? {
        let texts = license_files::texts_of(&library)?;
        document.add(library.into_component(texts));
    }
    Ok(document.into_text())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notices_are_up_to_date() {
        let written = std::fs::read_to_string(notices_file()).unwrap().replace("\r\n", "\n");
        assert!(written == notices().unwrap(), "run `cargo run --package notices` and commit the result");
    }
}
