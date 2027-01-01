use tempfile::TempDir;

use super::driver::Driver;
use crate::app::action::AfterQuitting;
use crate::app::command::Command;
use crate::updater::UpdateState;
use crate::updater::tests::{updater_for, valid_release};

/// Lets the application find version 9.0.0. The program is in the returned folder.
pub fn offer_update(driver: &mut Driver) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    let release = valid_release("9.0.0", "new program");
    driver.app().updater = updater_for(folder.path(), release, || {});
    folder
}

#[test]
fn an_update_is_installed_from_the_status_bar_and_asks_before_restarting() {
    let mut driver = Driver::new(&[("a.txt", "a\n")]);
    let folder = offer_update(&mut driver);
    driver.wait_until("the update is found", |app| matches!(app.updater.state(), UpdateState::Available(_)));
    assert!(driver.app().dialog.is_none());
    driver.click("Update to 9.0.0");
    driver.wait_until("the update is installed", |app| matches!(app.updater.state(), UpdateState::Installed(_)));
    assert_eq!(std::fs::read_to_string(folder.path().join("editor.exe")).unwrap(), "new program");

    driver.open("a.txt");
    driver.type_text("x");
    driver.click("Restart to Use 9.0.0");
    assert!(driver.app().dialog.is_some() && !driver.app().may_close);
    driver.click("Cancel");
    assert_eq!(driver.app().after_quitting, AfterQuitting::StayClosed);
    driver.click("Restart to Use 9.0.0");
    driver.click("Save All");
    assert!(driver.app().may_close);
    assert_eq!(driver.app().after_quitting, AfterQuitting::Restart);
    assert_eq!(driver.read("a.txt"), "xa\n");
}

#[test]
fn checks_only_happen_on_request_when_switched_off() {
    let mut driver = Driver::new(&[]);
    driver.app().settings.check_for_updates = false;
    let _folder = offer_update(&mut driver);
    driver.step();
    assert_eq!(driver.app().updater.state(), &UpdateState::Idle);
    driver.run(Command::CheckForUpdates);
    driver.wait_until("the update is offered", |app| app.dialog.is_some());
    driver.click("What's New");
    assert!(driver.app().dialog.is_none());
    driver.run(Command::CheckForUpdates);
    driver.wait_until("the update is offered again", |app| app.dialog.is_some());
    driver.click("Update");
    driver.wait_until("the update is installed", |app| matches!(app.updater.state(), UpdateState::Installed(_)));
}
