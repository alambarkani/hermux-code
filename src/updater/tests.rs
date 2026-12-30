use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;

use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::*;

const TIMEOUT: Duration = Duration::from_secs(10);

/// An installed program and a server with releases for it.
struct Fixture {
    folder: TempDir,
    updater: Updater,
    wakes: Receiver<()>,
}

impl Fixture {
    fn new(files: Vec<(&'static str, Vec<u8>)>) -> Self {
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
    files: Vec<(&'static str, Vec<u8>)>,
    wake: impl Fn() + Send + Sync + 'static,
) -> Updater {
    let program = folder.join("editor.exe");
    fs::write(&program, "old program").unwrap();
    let source = ReleaseSource {
        url: serve(files),
        current_version: Version::new(1, 2, 0),
    };
    Updater::new(source, Some(Installation::at(program)), wake)
}

/// Answers requests for the given paths, and with 404 for all others.
fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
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

pub fn packed(program: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(program.as_bytes()).unwrap();
    encoder.finish().unwrap()
}

pub fn manifest(version: &str, package: &[u8]) -> Vec<u8> {
    let sha256: String = Sha256::digest(package).iter().map(|byte| format!("{byte:02X}")).collect();
    let manifest = json!({"version": version, "package": "p.gz", "size": package.len(), "sha256": sha256});
    manifest.to_string().into_bytes()
}

#[test]
fn a_newer_release_replaces_the_program() {
    let package = packed("new program");
    let mut fixture = Fixture::new(vec![
        ("latest/download/latest.json", manifest("1.10.0", &package)),
        ("download/v1.10.0/p.gz", package),
    ]);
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
    let mut fixture = Fixture::new(vec![
        ("latest/download/latest.json", manifest("2.0.0", b"expected")),
        ("download/v2.0.0/p.gz", b"tampered".to_vec()),
    ]);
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
    let mut fixture = Fixture::new(vec![
        ("latest/download/latest.json", manifest("2.0.0", b"not compressed")),
        ("download/v2.0.0/p.gz", b"not compressed".to_vec()),
    ]);
    fixture.updater.check_now();
    fixture.next_event();
    fixture.updater.install();
    assert!(matches!(fixture.next_event(), UpdateEvent::InstallFailed(_)));
    assert_eq!((fixture.program().as_str(), fixture.file_count()), ("old program", 1));
}

#[test]
fn only_requested_checks_report_that_nothing_is_new() {
    for files in [vec![("latest/download/latest.json", manifest("1.2.0", b""))], Vec::new()] {
        let mut fixture = Fixture::new(files);
        fixture.updater.check_now();
        assert_eq!(fixture.next_event(), UpdateEvent::UpToDate);
    }
    let mut fixture = Fixture::new(vec![("latest/download/latest.json", b"{".to_vec())]);
    fixture.updater.check_regularly();
    fixture.wakes.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(fixture.updater.poll(), []);
    assert_eq!(fixture.updater.state(), &UpdateState::Idle);
    fixture.updater.check_now();
    assert!(matches!(fixture.next_event(), UpdateEvent::CheckFailed(_)));
}

#[test]
fn copies_that_were_not_installed_neither_check_on_their_own_nor_install() {
    let mut fixture = Fixture::new(vec![("latest/download/latest.json", manifest("2.0.0", b"x"))]);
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
