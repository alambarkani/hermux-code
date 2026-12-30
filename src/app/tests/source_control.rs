use std::fs;

use super::driver::Driver;
use crate::app::HermuxApp;
use crate::app::command::Command;
use crate::git::ChangeKind;

fn change_counts(app: &HermuxApp) -> Option<(usize, usize)> {
    let status = app.folder.as_ref()?.repository.status()?;
    Some((status.staged.len(), status.unstaged.len()))
}

fn repository_with_a_change() -> Driver {
    let mut driver = Driver::new(&[("a.txt", "one\ntwo\n")]);
    driver.git(&["init", "-q", "-b", "main"]);
    driver.git(&["config", "user.name", "Test"]);
    driver.git(&["config", "user.email", "test@example.com"]);
    driver.git(&["add", "."]);
    driver.git(&["commit", "-q", "-m", "First"]);
    fs::write(driver.path("a.txt"), "one\n2\n").unwrap();
    driver.run(Command::GitRefresh);
    driver.run(Command::ShowSourceControl);
    driver.app().folder.as_ref().unwrap().repository.refresh();
    // Earlier states also have one change: the file before it was added for the first time.
    driver.wait_until("the modification is listed", |app| {
        let status = app.folder.as_ref().and_then(|folder| folder.repository.status());
        status.is_some_and(|status| status.unstaged.iter().any(|change| change.kind == ChangeKind::Modified))
    });
    driver
}

#[test]
fn changes_are_committed_from_the_panel() {
    let mut driver = repository_with_a_change();
    driver.app().source_control.message = "Change two".to_owned();
    driver.step();
    driver.click("Commit All");
    driver.wait_until("the commit is done", |app| change_counts(app) == Some((0, 0)));
    assert_eq!(driver.app().source_control.message, "");
}

#[test]
fn changed_lines_are_marked_and_compared() {
    let mut driver = repository_with_a_change();
    driver.open("a.txt");
    driver.wait_until("the changed line is marked", |app| {
        app.buffers.iter().any(|buffer| buffer.markers().len() == 1)
    });
    driver.run(Command::GitShowChanges);
    driver.step();
    assert!(driver.has_label("a.txt (Working Tree)"));
}

#[test]
fn discarding_restores_the_file_after_a_question() {
    let mut driver = repository_with_a_change();
    let change = driver.app().folder.as_ref().unwrap().repository.status().unwrap().unstaged.clone();
    driver.app().perform(crate::app::action::Action::AskToDiscard(change));
    driver.step();
    assert_eq!(driver.read("a.txt"), "one\n2\n");
    driver.click("Discard Changes");
    driver.wait_until("the change is gone", |app| change_counts(app) == Some((0, 0)));
    assert_eq!(driver.read("a.txt").replace("\r\n", "\n"), "one\ntwo\n");
}
