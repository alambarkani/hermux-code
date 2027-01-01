use semver::Version;
use serde::Deserialize;

use super::signature::OFFICIAL_PUBLIC_KEY;

/// Where test builds look for releases, set while compiling. A variable that is read while
/// running would let other programs choose what gets installed.
const TEST_RELEASES_URL: Option<&str> = option_env!("HERMUX_RELEASES_URL");
const OFFICIAL_RELEASES_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const MANIFEST_NAME: &str = "latest.json";

/// What `latest.json` says about the newest version.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Release {
    pub version: Version,
    /// Name of the file with the compressed program.
    pub package: String,
    /// Bytes of the package.
    pub size: u64,
    /// Checksum of the package in hexadecimal digits.
    pub sha256: String,
}

impl Release {
    pub fn parse(manifest: &[u8]) -> Result<Self, String> {
        let release: Self =
            serde_json::from_slice(manifest).map_err(|error| format!("The release information is broken: {error}"))?;
        if release.package.contains(['/', '\\', '?', '#']) {
            return Err("The release information names an invalid package.".to_owned());
        }
        Ok(release)
    }
}

/// The releases of a GitHub repository, or anything with the same addresses.
#[derive(Clone, Debug)]
pub struct ReleaseSource {
    pub url: String,
    pub current_version: Version,
    /// Releases have to be signed with the private key that belongs to it.
    pub public_key: String,
}

impl ReleaseSource {
    pub fn official() -> Self {
        Self {
            url: TEST_RELEASES_URL.unwrap_or(OFFICIAL_RELEASES_URL).to_owned(),
            current_version: Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo only accepts valid versions"),
            public_key: OFFICIAL_PUBLIC_KEY.to_owned(),
        }
    }

    pub fn download_page(&self) -> String {
        format!("{}/latest", self.url)
    }

    pub fn release_notes_page(&self, version: &Version) -> String {
        format!("{}/tag/v{version}", self.url)
    }

    pub fn manifest_url(&self) -> String {
        format!("{}/latest/download/{MANIFEST_NAME}", self.url)
    }

    pub fn signature_url(&self, release: &Release) -> String {
        format!("{}/download/v{}/{MANIFEST_NAME}.minisig", self.url, release.version)
    }

    pub fn package_url(&self, release: &Release) -> String {
        format!("{}/download/v{}/{}", self.url, release.version, release.package)
    }
}
