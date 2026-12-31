//! The texts with which an extension presents itself.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::marketplace::{ListedExtension, MarketplaceSource};

const README_NAME: &str = "README.md";
const CHANGELOG_NAME: &str = "CHANGELOG.md";
/// Longer texts are not worth the time that showing them takes.
pub const MAX_DOCUMENT_BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtensionDocuments {
    pub readme: Option<String>,
    pub changelog: Option<String>,
}

/// Where the documents of an extension come from.
#[derive(Clone, Debug, PartialEq)]
pub enum DocumentSource {
    Folder(PathBuf),
    Marketplace { source: MarketplaceSource, extension: ListedExtension },
}

impl DocumentSource {
    /// Takes a while, because it reads files or downloads them.
    pub fn load(&self) -> Result<ExtensionDocuments, String> {
        Ok(ExtensionDocuments { readme: self.load_file(README_NAME)?, changelog: self.load_file(CHANGELOG_NAME)? })
    }

    fn load_file(&self, name: &str) -> Result<Option<String>, String> {
        let content = match self {
            Self::Folder(folder) => read(&folder.join(name))?,
            Self::Marketplace { source, extension } => source.download_document(extension, name)?,
        };
        Ok(content.map(|content| String::from_utf8_lossy(&content).into_owned()))
    }
}

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let mut content = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_DOCUMENT_BYTES).read_to_end(&mut content))
        .map_err(|error| error.to_string())?;
    Ok(Some(content))
}
