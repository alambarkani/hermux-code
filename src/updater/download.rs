use std::io::Read;

use super::release::{Release, ReleaseSource};
use super::signature;
use crate::http::{agent_for, sha256};

/// For the release information and its signature.
const MAX_INFORMATION_BYTES: u64 = 64 * 1024;
const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;
const CHUNK_BYTES: usize = 64 * 1024;

impl ReleaseSource {
    pub fn find_newer_release(&self) -> Result<Option<Release>, String> {
        // Without a manifest, nothing has been published yet.
        let Some(manifest) = self.read_if_published(&self.manifest_url())? else {
            return Ok(None);
        };
        let release = Release::parse(&manifest)?;
        if release.version <= self.current_version {
            return Ok(None);
        }
        // The manifest contains the checksum of the package, so its signature covers both.
        let signature = self
            .read_if_published(&self.signature_url(&release))?
            .ok_or("The update is not signed.")?;
        signature::verify(&manifest, &String::from_utf8_lossy(&signature), &self.public_key)?;
        Ok(Some(release))
    }

    fn read_if_published(&self, url: &str) -> Result<Option<Vec<u8>>, String> {
        let response = match agent_for(&self.url).get(url).call() {
            Err(ureq::Error::StatusCode(404)) => return Ok(None),
            response => response.map_err(|error| error.to_string())?,
        };
        let mut content = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(MAX_INFORMATION_BYTES)
            .read_to_end(&mut content)
            .map_err(|error| error.to_string())?;
        Ok(Some(content))
    }

    /// Returns the package after comparing it with its checksum. Reports progress from 0 to 1.
    pub fn download(&self, release: &Release, report_progress: impl Fn(f32)) -> Result<Vec<u8>, String> {
        if release.size > MAX_PACKAGE_BYTES {
            return Err("The update is too large.".to_owned());
        }
        let response = agent_for(&self.url)
            .get(self.package_url(release))
            .call()
            .map_err(|error| error.to_string())?;
        // One byte more than expected is enough to notice a wrong file.
        let mut reader = response.into_body().into_reader().take(release.size + 1);
        let mut package = Vec::new();
        let mut chunk = vec![0; CHUNK_BYTES];
        let mut reported_percent = 0;
        loop {
            let count = reader.read(&mut chunk).map_err(|error| error.to_string())?;
            if count == 0 {
                break;
            }
            package.extend_from_slice(&chunk[..count]);
            let percent = package.len() as u64 * 100 / release.size.max(1);
            if percent != reported_percent {
                reported_percent = percent;
                report_progress(percent as f32 / 100.0);
            }
        }
        if package.len() as u64 != release.size || !sha256(&package).eq_ignore_ascii_case(&release.sha256) {
            return Err("The downloaded file is damaged.".to_owned());
        }
        Ok(package)
    }
}
