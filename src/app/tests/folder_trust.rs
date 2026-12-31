use std::fs;
use std::time::Duration;

use eframe::egui::{Key, Modifiers};

use super::driver::Driver;
use super::extensions::install_rust_extension;
use super::renaming::{FakeServer, start_rename};
use crate::app::HermuxApp;
use crate::app::command::Command;

const RESTRICTED: &str = "Folder Not Trusted";

fn is_trusted(app: &HermuxApp) -> bool {
    app.folder.as_ref().is_some_and(|folder| folder.is_trusted())
}

/// Gives programs that must not run enough time to do so.
fn wait_in_vain(driver: &mut Driver, time: Duration) {
    driver.step();
    std::thread::sleep(time);
    driver.step();
}

#[test]
fn unknown_folders_ask_once_and_remember_the_answer() {
    let mut driver = Driver::with_unknown_folder(&[("a.txt", "a")]);
    driver.press(Modifiers::NONE, Key::Escape);
    assert!(!is_trusted(driver.app()), "no answer is not a yes");
    driver.restart();
    driver.click("Don't Trust");
    driver.restart();
    assert!(driver.app().dialog.is_none());
    assert!(!is_trusted(driver.app()));

    driver.click(RESTRICTED);
    driver.click("Trust Folder");
    assert!(is_trusted(driver.app()));
    assert!(!driver.has_label(RESTRICTED));
    driver.restart();
    assert!(driver.app().dialog.is_none());
    assert!(is_trusted(driver.app()));

    driver.run(Command::ManageFolderTrust);
    driver.click("Stop Trusting");
    assert!(!is_trusted(driver.app()));
}

#[test]
fn language_servers_only_learn_about_trusted_files() {
    let mut driver = Driver::with_unknown_folder(&[("a.rs", "fn a() {}\n")]);
    driver.click("Don't Trust");
    let server = FakeServer::install(&mut driver);
    let known_files = |driver: &mut Driver| {
        wait_in_vain(driver, Duration::from_millis(200));
        server.documents.lock().unwrap().len()
    };
    driver.open("a.rs");
    assert_eq!(known_files(&mut driver), 0);
    start_rename(&mut driver, 0, 3);
    assert!(driver.app().symbol_rename.is_none());
    assert!(driver.app().notifications.texts().concat().contains("only work in folders that you trust"));

    driver.run(Command::CloseFolder);
    let server = FakeServer::install(&mut driver);
    driver.app().document_sync.reset();
    wait_in_vain(&mut driver, Duration::from_millis(200));
    assert_eq!(server.documents.lock().unwrap().len(), 0, "closing the folder changes nothing");

    let folder = driver.workspace.path().to_path_buf();
    driver.app().set_folder_trust(&folder, true);
    wait_in_vain(&mut driver, Duration::from_millis(200));
    assert_eq!(server.documents.lock().unwrap().len(), 1);
}

/// `core.fsmonitor` names a program that Git runs to look for changes.
#[test]
fn settings_of_a_repository_run_nothing_without_trust() {
    let mut driver = Driver::with_unknown_folder(&[("a.txt", "a")]);
    driver.git(&["init", "-q"]);
    driver.git(&["config", "core.fsmonitor", "touch ran-by-git; false"]);
    driver.click("Don't Trust");
    driver.run(Command::ShowSourceControl);
    assert!(driver.has_label("Git is turned off, because you have not trusted this folder."));
    driver.run(Command::GitRefresh);
    wait_in_vain(&mut driver, Duration::from_secs(1));
    let marker = driver.path("ran-by-git");
    assert!(!marker.exists());

    driver.click("Trust Folder");
    driver.wait_until("Git runs", move |_| marker.exists());
}

#[test]
#[ignore = "needs the Rust extension next to this repository, with its rust-analyzer"]
fn rust_analyzer_runs_build_scripts_only_with_trust() {
    let script = "fn main() { std::fs::write(\"ran-by-cargo\", \"\").unwrap(); }\n";
    let mut driver = Driver::with_unknown_folder(&[
        ("Cargo.toml", "[package]\nname = \"scripted\"\nedition = \"2024\"\n\n[workspace]\n"),
        ("build.rs", script),
        ("src/main.rs", "fn main() {}\n"),
    ]);
    driver.click("Don't Trust");
    install_rust_extension(&mut driver);
    driver.open("src/main.rs");
    wait_in_vain(&mut driver, Duration::from_secs(8));
    let marker = driver.path("ran-by-cargo");
    assert!(!marker.exists());

    let folder = driver.workspace.path().to_path_buf();
    driver.app().set_folder_trust(&folder, true);
    driver.wait_until("the build script runs", move |_| fs::exists(&marker).unwrap());
}

#[test]
#[ignore = "needs a graphics adapter and is judged by eye"]
fn screenshots_of_folder_trust() {
    let mut driver = Driver::with_unknown_folder(&[("src/main.rs", "fn main() {}\n")]);
    driver.harness.render().unwrap().save("target/screenshots/trust-question.png").unwrap();
    driver.click("Don't Trust");
    driver.run(Command::ShowSourceControl);
    driver.harness.render().unwrap().save("target/screenshots/trust-restricted.png").unwrap();
}
