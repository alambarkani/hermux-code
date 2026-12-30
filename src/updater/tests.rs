use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::LazyLock;

use flate2::Compression;
use flate2::write::GzEncoder;
use minisign::{KeyAlgorithm, KeyPair};
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::*;

const TIMEOUT: Duration = Duration::from_secs(10);
static KEYS: LazyLock<KeyPair> = LazyLock::new(new_keys);

/// Paths below the address of the releases, with the content.
type PublishedFiles = Vec<(String, Vec<u8>)>;

fn new_keys() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::default()).unwrap()
}

/// An installed program and a server with releases for it.
struct Fixture {
    folder: TempDir,
    updater: Updater,
    wakes: Receiver<()>,
}

impl Fixture {
    fn new(files: PublishedFiles) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (sender, wakes) = unbounded();
        let updater = updater_for(folder.path(), files, move || {
            let _ = sender.send(());
        });
        Self { folder, updater, wakes }
    }

    fn next_event(&mut self) -> UpdateEvent {
        loop {
            self.wakes.recv_timeout(TIMEOUT).expect("something happens");
            if let Some(event) = self.updater.poll().pop() {
                return event;
            }
        }
    }

    fn program(&self) -> String {
        fs::read_to_string(self.folder.path().join("editor.exe")).unwrap()
    }

    fn file_count(&self) -> usize {
        fs::read_dir(self.folder.path()).unwrap().count()
    }
}

/// An updater for a program in the folder, with releases served from this process.
pub fn updater_for(
    folder: &Path,
    files: PublishedFiles,
    wake: impl Fn() + Send + Sync + 'static,
) -> Updater {
    let program = folder.join("editor.exe");
    fs::write(&program, "old program").unwrap();
    let source = ReleaseSource {
        url: serve(files),
        current_version: Version::new(1, 2, 0),
        public_key: KEYS.pk.to_box().unwrap().to_string(),
    };
    Updater::new(source, Some(Installation::at(program)), wake)
}

/// Answers requests for the given paths, and with 404 for all others.
fn serve(files: PublishedFiles) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/releases", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
            let request = lines.next().unwrap();
            lines.take_while(|line| !line.is_empty()).for_each(drop);
            let path = request.split(' ').nth(1).unwrap().trim_start_matches("/releases/").to_owned();
            let (status, body) = match files.iter().find(|(name, _)| *name == path) {
                Some((_, body)) => ("200 OK", body.as_slice()),
                None => ("404 Not Found", &[][..]),
            };
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        }
    });
    url
}

fn packed(program: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(program.as_bytes()).unwrap();
    encoder.finish().unwrap()
}

/// The files of a signed release, whose package can differ from the announced one.
fn release(version: &str, announced_package: &[u8], package: &[u8]) -> PublishedFiles {
    let manifest = manifest(version, announced_package);
    let signature = sign(&manifest, &KEYS);
    vec![
        ("latest/download/latest.json".to_owned(), manifest),
        (format!("download/v{version}/latest.json.minisig"), signature),
        (format!("download/v{version}/p.gz"), package.to_vec()),
    ]
}

pub fn valid_release(version: &str, program: &str) -> PublishedFiles {
    let package = packed(program);
    release(version, &package, &package)
}

fn sign(content: &[u8], keys: &KeyPair) -> Vec<u8> {
    minisign::sign(None, &keys.sk, content, None, None).unwrap().to_string().into_bytes()
}

fn manifest(version: &str, package: &[u8]) -> Vec<u8> {
    let sha256: String = Sha256::digest(package).iter().map(|byte| format!("{byte:02X}")).collect();
    let manifest = json!({"version": version, "package": "p.gz", "size": package.len(), "sha256": sha256});
    manifest.to_string().into_bytes()
}

#[test]
fn a_newer_release_replaces_the_program() {
    let mut fixture = Fixture::new(valid_release("1.10.0", "new program"));
    fixture.updater.check_regularly();
    assert!(matches!(fixture.next_event(), UpdateEvent::Found { .. }));
    fixture.updater.install();
    let version = Version::new(1, 10, 0);
    assert_eq!(fixture.next_event(), UpdateEvent::Installed(version.clone()));
    assert_eq!(fixture.updater.state(), &UpdateState::Installed(version));
    assert_eq!((fixture.program().as_str(), fixture.file_count()), ("new program", 2));
    fixture.updater.installation.as_ref().unwrap().remove_replaced_programs();
    assert_eq!((fixture.program().as_str(), fixture.file_count()), ("new program", 1));
}

#[test]
fn damaged_downloads_change_nothing_and_can_be_repeated() {
    let mut fixture = Fixture::new(release("2.0.0", b"expected", b"tampered"));
    fixture.updater.check_now();
    fixture.next_event();
    for _ in 0..2 {
        fixture.updater.install();
        assert_eq!(
            fixture.next_event(),
            UpdateEvent::InstallFailed("The downloaded file is damaged.".to_owned())
        );
    }
    assert_eq!((fixture.program().as_str(), fixture.file_count()), ("old program", 1));
}

#[test]
fn packages_that_cannot_be_unpacked_change_nothing() {
    let mut fixture = Fixture::new(release("2.0.0", b"not compressed", b"not compressed"));
    fixture.updater.check_now();
    fixture.next_event();
    fixture.updater.install();
    assert!(matches!(fixture.next_event(), UpdateEvent::InstallFailed(_)));
    assert_eq!((fixture.program().as_str(), fixture.file_count()), ("old program", 1));
}

#[test]
fn only_requested_checks_report_that_nothing_is_new() {
    for files in [valid_release("1.2.0", "same program"), Vec::new()] {
        let mut fixture = Fixture::new(files);
        fixture.updater.check_now();
        assert_eq!(fixture.next_event(), UpdateEvent::UpToDate);
    }
    let mut fixture = Fixture::new(vec![("latest/download/latest.json".to_owned(), b"{".to_vec())]);
    fixture.updater.check_regularly();
    fixture.wakes.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(fixture.updater.poll(), []);
    assert_eq!(fixture.updater.state(), &UpdateState::Idle);
    fixture.updater.check_now();
    assert!(matches!(fixture.next_event(), UpdateEvent::CheckFailed(_)));
}

#[test]
fn copies_that_were_not_installed_neither_check_on_their_own_nor_install() {
    let mut fixture = Fixture::new(valid_release("2.0.0", "new program"));
    fixture.updater.installation = None;
    assert_eq!(fixture.updater.check_regularly(), None);
    fixture.updater.check_now();
    assert!(matches!(fixture.next_event(), UpdateEvent::Found { .. }));
    fixture.updater.install();
    assert!(matches!(fixture.updater.state(), UpdateState::Available(_)));
}

#[test]
fn packages_cannot_come_from_another_address() {
    let manifest = br#"{"version": "2.0.0", "package": "../../evil/p.gz", "size": 1, "sha256": ""}"#;
    assert!(Release::parse(manifest).is_err());
}

#[test]
fn releases_without_the_right_signature_are_refused() {
    let genuine = valid_release("2.0.0", "new program");
    let mut unsigned = genuine.clone();
    unsigned.remove(1);
    let mut signed_by_others = genuine.clone();
    signed_by_others[1].1 = sign(&genuine[0].1, &new_keys());
    let mut changed_afterwards = genuine.clone();
    changed_afterwards[0].1 = manifest("2.0.0", &packed("evil program"));
    // An old release cannot be passed off as a newer one either.
    let mut renamed = valid_release("3.0.0", "new program");
    renamed[1].1 = genuine[1].1.clone();

    let wrong = "The signature of the update is wrong.";
    for (files, error) in [
        (unsigned, "The update is not signed."),
        (signed_by_others, wrong),
        (changed_afterwards, wrong),
        (renamed, wrong),
    ] {
        let mut fixture = Fixture::new(files);
        fixture.updater.check_now();
        assert_eq!(fixture.next_event(), UpdateEvent::CheckFailed(error.to_owned()));
        fixture.updater.install();
        assert_eq!((fixture.program().as_str(), fixture.file_count()), ("old program", 1));
    }
}

#[test]
fn copies_without_a_key_refuse_all_releases() {
    let mut fixture = Fixture::new(valid_release("2.0.0", "new program"));
    fixture.updater.source.public_key = "untrusted comment: placeholder\n".to_owned();
    fixture.updater.check_now();
    assert!(matches!(fixture.next_event(), UpdateEvent::CheckFailed(_)));
}
