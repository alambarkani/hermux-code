use super::driver::Driver;
use crate::app::action::Action;

const MANIFEST: &str = r#"(
    name: "Unity",
    hidden_files: [(with_file: "ProjectVersion.txt", patterns: ["*.meta"])],
    companion_files: [(with_file: "ProjectVersion.txt", ending: ".meta")],
)"#;

fn unity_project(marker: &str) -> Driver {
    let files = ["Scripts.meta", "Scripts/Player.cs", "Scripts/Player.cs.meta", "Scripts/Enemy.cs.meta", marker];
    let mut driver = Driver::new(&files.map(|name| (name, name)));
    driver.install_extension("unity", MANIFEST);
    driver
}

#[test]
fn renamed_files_and_folders_take_their_companions_along() {
    let mut driver = unity_project("ProjectVersion.txt");
    driver.open("Scripts/Player.cs");
    driver.open("Scripts/Player.cs.meta");
    let (script, folder) = (driver.path("Scripts/Player.cs"), driver.path("Scripts"));
    driver.app().rename_item(&script, "Hero.cs");
    assert_eq!(driver.read("Scripts/Hero.cs.meta"), "Scripts/Player.cs.meta");
    assert!(!driver.path("Scripts/Player.cs.meta").exists());
    assert_eq!(driver.tab_titles(), ["Hero.cs", "Hero.cs.meta"]);

    driver.app().rename_item(&folder, "Code");
    assert_eq!(driver.read("Code.meta"), "Scripts.meta");
    assert!(driver.path("Code/Hero.cs").exists() && !driver.path("Scripts.meta").exists());

    // The forgotten companion of another file would be lost.
    let script = driver.path("Code/Hero.cs");
    driver.app().rename_item(&script, "Enemy.cs");
    driver.wait_for_label("Enemy.cs.meta already exists.");
    assert_eq!(driver.read("Code/Hero.cs.meta"), "Scripts/Player.cs.meta");
    assert!(script.exists());
}

#[test]
fn deleted_files_take_their_companions_along() {
    let mut driver = unity_project("ProjectVersion.txt");
    driver.open("Scripts/Player.cs.meta");
    let script = driver.path("Scripts/Player.cs");
    driver.app().actions.push(Action::AskToDelete(script.clone()));
    driver.wait_for_label("It is moved to the Recycle Bin together with Player.cs.meta, so you can restore it.");
    driver.click("Move to Recycle Bin");
    driver.step();
    assert!(!script.exists() && !driver.path("Scripts/Player.cs.meta").exists());
    assert!(driver.path("Scripts/Enemy.cs.meta").exists());
    assert!(driver.tab_titles().is_empty());
}

#[test]
fn other_projects_have_no_companions() {
    let mut driver = unity_project("other.txt");
    let script = driver.path("Scripts/Player.cs");
    driver.app().rename_item(&script, "Hero.cs");
    assert!(driver.path("Scripts/Hero.cs").exists() && driver.path("Scripts/Player.cs.meta").exists());
}
