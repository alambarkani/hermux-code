use std::io::Read;

use super::listing::{self, ListedExtension};
use crate::http::{agent_for, sha256};

/// Where test builds look for extensions, set while compiling. A variable that is read while
/// running would let other programs choose what gets installed.
const TEST_MARKETPLACE_URL: Option<&str> = option_env!("HERMUX_MARKETPLACE_URL");
#[cfg(not(test))]
const OFFICIAL_MARKETPLACE_URL: &str = "https://raw.githubusercontent.com/alambarkani/hermux-marketplace/main";
/// Tests must not depend on the network. Nothing listens here.
#[cfg(test)]
const OFFICIAL_MARKETPLACE_URL: &str = "http://127.0.0.1:1";

const LISTING_NAME: &str = "marketplace.ron";
const MAX_LISTING_BYTES: u64 = 4 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// The files of the marketplace's repository, or anything with the same addresses.
#[derive(Clone, Debug)]
pub struct MarketplaceSource {
    url: String,
}

impl MarketplaceSource {
    pub fn official() -> Self {
        Self::at(TEST_MARKETPLACE_URL.unwrap_or(OFFICIAL_MARKETPLACE_URL))
    }

    pub fn at(url: impl Into<String>) -> Self {
        Self { url: url.into() }
    }

    pub fn load_listing(&self) -> Result<Vec<ListedExtension>, String> {
        let content = self.download(LISTING_NAME, MAX_LISTING_BYTES)?;
        listing::parse(&String::from_utf8_lossy(&content))
    }

    /// Returns the files with their paths, after comparing them with their checksums.
    pub fn download_files(&self, extension: &ListedExtension) -> Result<Vec<(String, Vec<u8>)>, String> {
        let download = |path: &str, checksum: &str| {
            let content = self.download(&format!("extensions/{}/{path}", extension.id), MAX_FILE_BYTES)?;
            if !sha256(&content).eq_ignore_ascii_case(checksum) {
                // Right after a new version was published, the list and the files can differ for a while.
                return Err(format!("{path} does not match the list of the marketplace. Try again in a few minutes."));
            }
            Ok((path.to_owned(), content))
        };
        extension.files.iter().map(|file| download(&file.path, &file.sha256)).collect()
    }

    fn download(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
        let response = agent_for(&self.url)
            .get(format!("{}/{path}", self.url))
            .call()
            .map_err(|error| error.to_string())?;
        let mut content = Vec::new();
        // One byte more than allowed is enough to notice a file that is too large.
        let mut reader = response.into_body().into_reader().take(max_bytes + 1);
        reader.read_to_end(&mut content).map_err(|error| error.to_string())?;
        if content.len() as u64 > max_bytes {
            return Err(format!("{path} is too large."));
        }
        Ok(content)
    }
}
