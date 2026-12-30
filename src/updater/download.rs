use std::io::Read;
use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use super::release::{Release, ReleaseSource};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const MAX_MANIFEST_BYTES: u64 = 64 * 1024;
const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;
const CHUNK_BYTES: usize = 64 * 1024;

impl ReleaseSource {
    pub fn find_newer_release(&self) -> Result<Option<Release>, String> {
        let response = match self.agent().get(self.manifest_url()).call() {
            // Nothing has been published yet.
            Err(ureq::Error::StatusCode(404)) => return Ok(None),
            response => response.map_err(|error| error.to_string())?,
        };
        let mut manifest = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(MAX_MANIFEST_BYTES)
            .read_to_end(&mut manifest)
            .map_err(|error| error.to_string())?;
        let release = Release::parse(&manifest)?;
        Ok((release.version > self.current_version).then_some(release))
    }

    /// Returns the package after comparing it with its checksum. Reports progress from 0 to 1.
    pub fn download(&self, release: &Release, report_progress: impl Fn(f32)) -> Result<Vec<u8>, String> {
        if release.size > MAX_PACKAGE_BYTES {
            return Err("The update is too large.".to_owned());
        }
        let response = self
            .agent()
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
        let checksum: String = Sha256::digest(&package).iter().map(|byte| format!("{byte:02x}")).collect();
        if package.len() as u64 != release.size || !checksum.eq_ignore_ascii_case(&release.sha256) {
            return Err("The downloaded file is damaged.".to_owned());
        }
        Ok(package)
    }

    fn agent(&self) -> Agent {
        // The system's own implementation knows its certificates, also those of companies.
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        Agent::config_builder()
            .https_only(self.url.starts_with("https:"))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(DOWNLOAD_TIMEOUT))
            .user_agent(concat!("HermuxCode/", env!("CARGO_PKG_VERSION")))
            .tls_config(tls)
            .build()
            .into()
    }
}
