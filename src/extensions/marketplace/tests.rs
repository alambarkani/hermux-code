use std::fs;
use std::path::Path;

use tempfile::TempDir;

use super::*;
use crate::extensions::editor_requirement::plain_version;
use crate::extensions::load_extensions;
use crate::http::sha256;
use crate::http::test_server::{PublishedFiles, serve};

const TIMEOUT: Duration = Duration::from_secs(20);

/// Everything that a marketplace with a single extension publishes. Takes the name and the
/// description from the manifest.
pub fn published(id: &str, version: &str, files: &[(&str, &str)]) -> PublishedFiles {
    #[derive(serde::Deserialize)]
    struct Described {
        name: String,
        #[serde(default)]
        description: String,
        #[serde(default, deserialize_with = "plain_version")]
        minimum_editor_version: Option<Version>,
    }
    let manifest = files.iter().find(|(path, _)| *path == "extension.ron").unwrap().1;
    let Described { name, description, minimum_editor_version } = ron::from_str(manifest).unwrap();
    let listed: String = files
        .iter()
        .map(|(path, content)| format!("(path: {path:?}, sha256: {:?}),", sha256(content.as_bytes())))
        .collect();
    let requirement = minimum_editor_version
        .map_or_else(String::new, |version| format!("minimum_editor_version: \"{version}\","));
    let listing = format!(
        "(extensions: [(id: {id:?}, version: {version:?}, {requirement} name: {name:?}, description: {description:?}, files: [{listed}])])"
    );
    let files = files
        .iter()
        .map(|(path, content)| (format!("extensions/{id}/{path}"), content.as_bytes().to_vec()));
    files.chain([("v1/marketplace.ron".to_owned(), listing.into_bytes())]).collect()
}

pub fn marketplace_for(folder: &Path, files: PublishedFiles, wake: impl Fn() + Send + Sync + 'static) -> Marketplace {
    Marketplace::new(MarketplaceSource::at(serve(files)), folder.to_path_buf(), wake)
}

struct Fixture {
    config: TempDir,
    marketplace: Marketplace,
    wakes: Receiver<()>,
}

impl Fixture {
    fn new(files: PublishedFiles) -> Self {
        let config = tempfile::tempdir().unwrap();
        let (sender, wakes) = unbounded();
        let marketplace = marketplace_for(&config.path().join("extensions"), files, move || {
            let _ = sender.send(());
        });
        let mut fixture = Self { config, marketplace, wakes };
        fixture.marketplace.load_if_outdated();
        fixture.wait();
        fixture
    }

    fn wait(&mut self) -> Option<MarketplaceEvent> {
        self.wakes.recv_timeout(TIMEOUT).expect("something happens");
        self.marketplace.poll().pop()
    }

    fn install(&mut self, id: &str) -> MarketplaceEvent {
        let extension = self.marketplace.find(id).expect("the extension is listed").clone();
        self.marketplace.install(extension);
        self.wait().unwrap()
    }

    fn folder(&self) -> PathBuf {
        self.config.path().join("extensions")
    }

    /// Nothing unfinished may stay behind.
    fn config_entries(&self) -> usize {
        fs::read_dir(self.config.path()).unwrap().count()
    }
}

fn manifest(version: &str) -> String {
    format!(r#"(name: "Go", version: "{version}")"#)
}

#[test]
fn an_extension_is_installed_with_all_files_and_replaces_the_earlier_version() {
    let manifest = manifest("1.10.0");
    let mut fixture = Fixture::new(published("go", "1.10.0", &[("extension.ron", &manifest), ("bin/server", "new")]));
    let folder = fixture.folder().join("go");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("extension.ron"), r#"(name: "Go", version: "1.9.0")"#).unwrap();
    fs::write(folder.join("obsolete"), "").unwrap();
    let earlier = load_extensions(&fixture.folder());
    assert!(fixture.marketplace.update_for(&earlier.extensions[0]).is_some());
    let installed = MarketplaceEvent::Installed { name: "Go".to_owned(), version: Version::new(1, 10, 0) };
    assert_eq!(fixture.install("go"), installed);
    assert_eq!(fs::read_to_string(folder.join("bin/server")).unwrap(), "new");
    assert!(!folder.join("obsolete").exists());
    let current = load_extensions(&fixture.folder());
    assert_eq!(fixture.marketplace.update_for(&current.extensions[0]), None);
    assert_eq!(fixture.config_entries(), 1);
}

#[test]
fn versions_for_a_newer_editor_are_no_updates() {
    let manifest = r#"(name: "Go", version: "2.0.0", minimum_editor_version: "999.0.0")"#;
    let mut fixture = Fixture::new(published("go", "2.0.0", &[("extension.ron", manifest)]));
    let folder = fixture.folder().join("go");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("extension.ron"), r#"(name: "Go", version: "1.0.0")"#).unwrap();
    let installed = load_extensions(&fixture.folder()).extensions.remove(0);
    assert_eq!(fixture.marketplace.update_for(&installed), None);
    assert!(fixture.marketplace.unusable_update_for(&installed).is_some());
    let MarketplaceEvent::Failed(error) = fixture.install("go") else { panic!("it was installed") };
    assert!(error.contains("needs HermuxCode 999.0.0"), "{error}");
    assert_eq!(load_extensions(&fixture.folder()).extensions[0].version, installed.version);
}

#[test]
fn damaged_missing_and_unusable_files_change_nothing() {
    let manifest = manifest("2.0.0");
    let genuine = published("go", "2.0.0", &[("bin/server", "a"), ("extension.ron", &manifest)]);
    let mut damaged = genuine.clone();
    damaged[0].1 = b"b".to_vec();
    let mut missing = genuine;
    missing.remove(0);
    let from_the_future = r#"(name: "Go", language_servers: "none")"#;
    let unusable = published("go", "2.0.0", &[("extension.ron", from_the_future)]);
    for files in [damaged, missing, unusable] {
        let mut fixture = Fixture::new(files);
        let folder = fixture.folder().join("go");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("extension.ron"), "earlier").unwrap();
        assert!(matches!(fixture.install("go"), MarketplaceEvent::Failed(_)));
        assert_eq!(fs::read_to_string(folder.join("extension.ron")).unwrap(), "earlier");
        assert_eq!(fixture.config_entries(), 1);
    }
}

#[test]
fn an_unreachable_or_broken_list_is_reported() {
    for files in [Vec::new(), vec![("marketplace.ron".to_owned(), b"(".to_vec())]] {
        let fixture = Fixture::new(files);
        assert!(fixture.marketplace.error().is_some());
        assert!(!fixture.marketplace.is_loading());
    }
}

#[cfg(windows)]
#[test]
fn linked_extensions_are_not_updated_and_keep_their_files_when_removed() {
    let manifest = manifest("2.0.0");
    let mut fixture = Fixture::new(published("go", "2.0.0", &[("extension.ron", &manifest)]));
    let source = tempfile::tempdir().unwrap();
    fs::write(source.path().join("extension.ron"), r#"(name: "Go", version: "1.0.0")"#).unwrap();
    fs::create_dir(fixture.folder()).unwrap();
    let link = fixture.folder().join("go");
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([&link, source.path()])
        .output()
        .unwrap()
        .status;
    assert!(status.success());
    let extension = load_extensions(&fixture.folder()).extensions.remove(0);
    assert!(extension.is_linked);
    assert_eq!(fixture.marketplace.update_for(&extension), None);
    assert!(matches!(fixture.install("go"), MarketplaceEvent::Failed(_)));
    fixture.marketplace.remove(&extension);
    assert_eq!(fixture.wait(), Some(MarketplaceEvent::Removed { name: "Go".to_owned() }));
    assert!(!link.exists() && source.path().join("extension.ron").exists());
}
