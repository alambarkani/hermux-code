use super::driver::Driver;
use crate::app::command::Command;

const MANIFEST: &str = r#"(name: "Unity", hidden_files: [(with_file: "ProjectVersion.txt", patterns: ["*.meta", "/*.csproj"])])"#;

fn explorer(driver: &mut Driver) -> Vec<String> {
    driver.app().folder.as_mut().unwrap().tree.rows().iter().map(|row| row.name.clone()).collect()
}

fn wait_for_index(driver: &mut Driver, expected: &[&str]) {
    driver.wait_until("quick open knows the files", |app| {
        let files = app.folder.as_ref().unwrap().index.files();
        files.iter().map(|file| file.label.as_str()).eq(expected.iter().copied())
    });
}

fn search(driver: &mut Driver) -> Vec<String> {
    driver.step();
    driver.wait_until("the search is done", |app| app.search.can_replace());
    driver.app().search.search.results.iter().map(|file| file.label.clone()).collect()
}

#[test]
fn files_that_an_extension_hides_are_left_out_until_the_user_wants_them() {
    let all = ["Game.csproj", "Player.cs", "Player.cs.meta", "ProjectVersion.txt"];
    let visible = ["Player.cs", "ProjectVersion.txt"];
    let mut driver = Driver::new(&all.map(|name| (name, "needle")));
    wait_for_index(&mut driver, &all);

    driver.install_extension("unity", MANIFEST);
    assert_eq!(explorer(&mut driver), visible);
    wait_for_index(&mut driver, &visible);
    driver.run(Command::FindInFiles);
    driver.type_text("needle");
    assert_eq!(search(&mut driver), visible);

    let mut settings = driver.app().settings.clone();
    settings.show_hidden_files = true;
    driver.app().apply_settings(settings);
    assert_eq!(explorer(&mut driver), all);
    wait_for_index(&mut driver, &all);
    assert_eq!(search(&mut driver), all);

    driver.restart();
    driver.app().settings.show_hidden_files = false;
    let root = driver.path("");
    driver.app().open_folder(&root);
    assert_eq!(explorer(&mut driver), visible);
}

#[test]
fn other_folders_show_everything() {
    let mut driver = Driver::new(&[("Game.csproj", ""), ("a.meta", "")]);
    driver.install_extension("unity", MANIFEST);
    assert_eq!(explorer(&mut driver), ["a.meta", "Game.csproj"]);
}
