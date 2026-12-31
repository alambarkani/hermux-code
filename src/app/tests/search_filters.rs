use eframe::egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;

use super::driver::Driver;
use super::screenshots::save;
use crate::app::action::Action;
use crate::app::command::Command;
use crate::theme::ThemeKind;

fn wait_for_results(driver: &mut Driver) {
    driver.wait_until("the search is done", |app| app.search.can_replace());
}

fn found(driver: &mut Driver) -> Vec<String> {
    driver.app().search.search.results.iter().map(|file| file.label.clone()).collect()
}

#[test]
fn filters_narrow_the_search_and_still_count_while_hidden() {
    let mut driver = Driver::new(&[("a.rs", "needle"), ("b.txt", "needle"), ("old/c.rs", "needle")]);
    driver.run(Command::FindInFiles);
    driver.type_text("needle");
    wait_for_results(&mut driver);
    assert_eq!(found(&mut driver), ["a.rs", "b.txt", "old/c.rs"]);

    driver.click("Toggle File Filters");
    driver.type_text("*.rs");
    driver.press(Modifiers::NONE, Key::Tab);
    driver.type_text("old");
    assert!(!driver.app().search.can_replace(), "the results are for the earlier filter");
    wait_for_results(&mut driver);
    assert_eq!(driver.app().search.filter.include, "*.rs");
    assert_eq!(found(&mut driver), ["a.rs"]);

    driver.click("Toggle File Filters");
    assert!(!driver.has_label("Files to include"));
    driver.click("Refresh");
    wait_for_results(&mut driver);
    assert_eq!(found(&mut driver), ["a.rs"]);

    driver.click("Clear Search Results");
    assert_eq!(driver.app().search.filter.exclude, "old");
    driver.click("Toggle File Filters");
    driver.type_text("{");
    driver.app().search.query.pattern = "needle".to_owned();
    driver.wait_for_label("Invalid file pattern: {");
    assert!(found(&mut driver).is_empty());
}

#[test]
fn tab_goes_from_field_to_field() {
    let mut driver = Driver::new(&[]);
    driver.run(Command::ReplaceInFiles);
    driver.click("Toggle File Filters");
    driver.run(Command::ReplaceInFiles);
    for text in ["a", "b", "c", "d"] {
        driver.type_text(text);
        driver.press(Modifiers::NONE, Key::Tab);
    }
    let search = &driver.app().search;
    let texts = [&search.query.pattern, &search.replacement, &search.filter.include, &search.filter.exclude];
    assert_eq!(texts, ["a", "b", "c", "d"]);
}

#[test]
fn replacing_only_changes_files_of_a_search_with_the_current_query_and_filters() {
    let mut driver = Driver::new(&[("a.rs", "needle"), ("b.txt", "needle other")]);
    driver.run(Command::ReplaceInFiles);
    driver.type_text("needle");
    wait_for_results(&mut driver);
    driver.app().search.replacement = "thread".to_owned();
    driver.app().search.filter.exclude = "*.txt".to_owned();
    driver.app().perform(Action::AskToReplaceInFiles);
    assert!(driver.app().dialog.is_none());
    driver.app().perform(Action::ReplaceInFiles);
    assert_eq!(driver.read("a.rs"), "needle");

    driver.step();
    wait_for_results(&mut driver);
    driver.app().search.query.pattern = "other".to_owned();
    driver.app().perform(Action::ReplaceInFiles);
    driver.app().search.query.pattern = "needle".to_owned();
    driver.step();
    wait_for_results(&mut driver);
    driver.click("Replace All");
    assert!(driver.has_label("Replace in 1 file?"));
    driver.click("Replace");
    assert_eq!(driver.read("a.rs"), "thread");
    assert_eq!(driver.read("b.txt"), "needle other");
}

#[test]
fn the_explorer_searches_in_one_folder() {
    let mut driver = Driver::new(&[("[id]/a.txt", "needle"), ("i/b.txt", "needle"), ("c.txt", "needle")]);
    driver.app().search.query.pattern = "needle".to_owned();
    driver.harness.get_by_label("[id]").click_secondary();
    driver.step();
    driver.click("Find in Folder…");
    wait_for_results(&mut driver);
    assert!(driver.has_label("Files to include"));
    assert_eq!(found(&mut driver), ["[id]/a.txt"]);

    let root = driver.workspace.path().to_path_buf();
    driver.app().perform(Action::FindInFolder(root));
    driver.step();
    wait_for_results(&mut driver);
    assert_eq!(found(&mut driver).len(), 3);
}

#[test]
fn another_folder_is_searched_with_the_same_query() {
    let mut driver = Driver::new(&[("a.txt", "needle")]);
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join("other.txt"), "needle").unwrap();
    driver.run(Command::FindInFiles);
    driver.type_text("needle");
    wait_for_results(&mut driver);
    driver.app().open_folder(other.path());
    driver.step();
    wait_for_results(&mut driver);
    assert_eq!(found(&mut driver), ["other.txt"]);
}

/// `cargo test screenshots_of_search_filters -- --ignored`, then see `target/screenshots`.
#[test]
#[ignore = "needs a graphics adapter and is judged by eye"]
fn screenshots_of_search_filters() {
    let mut driver = Driver::new(&[("src/a.rs", "let needle = 1;\n"), ("src/b.rs", "needle\n"), ("c.txt", "needle\n")]);
    for (theme, name) in [(ThemeKind::HermuxDark, "dark"), (ThemeKind::HermuxLight, "light")] {
        driver.app().perform(Action::SetTheme(theme));
        driver.app().search = Default::default();
        driver.run(Command::ReplaceInFiles);
        driver.type_text("needle");
        driver.click("Toggle File Filters");
        wait_for_results(&mut driver);
        save(&mut driver, &format!("30-search-filters-empty-{name}"));
        driver.type_text("*.rs, tools");
        driver.press(Modifiers::NONE, Key::Tab);
        driver.type_text("node_modules, b.rs");
        wait_for_results(&mut driver);
        save(&mut driver, &format!("31-search-filters-{name}"));
        driver.click("Toggle File Filters");
        save(&mut driver, &format!("32-search-filters-hidden-{name}"));
        driver.app().search.filter.include = "src/components/{buttons,dialogs/**/*.{tsx,css}".to_owned();
        driver.wait_until("the pattern is refused", |app| app.search.search.error.is_some());
        save(&mut driver, &format!("33-search-filters-invalid-{name}"));
        driver.app().search.filter.include = "*.none".to_owned();
        driver.wait_for_label("No results found in files that match the filters.");
        save(&mut driver, &format!("34-search-filters-no-results-{name}"));
    }
}
