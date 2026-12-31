use std::fs;

use eframe::egui::{Key, Modifiers, pos2};

use egui_kittest::kittest::Queryable;

use super::driver::Driver;
use super::renaming::{FakeServer, start_rename, submit};
use super::updating::offer_update;
use crate::app::command::Command;
use crate::theme::ThemeKind;

pub(super) fn save(driver: &mut Driver, name: &str) {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/target/screenshots");
    fs::create_dir_all(folder).unwrap();
    let image = driver.harness.render().unwrap();
    image.save(format!("{folder}/{name}.png")).unwrap();
}

/// Renders the main views for a look at the design:
/// `cargo test screenshots -- --ignored`, then see `target/screenshots`.
#[test]
#[ignore = "needs a graphics adapter and is judged by eye"]
fn screenshots_of_the_main_views() {
    let source = include_str!("../../editor/document.rs");
    let mut driver = Driver::new(&[
        ("src/document.rs", source),
        ("src/app.tsx", "export const App = () => <div className=\"app\">Hello</div>;\n"),
        ("src/styles/main.css", ".app { color: #F2A900; }\n"),
        ("Cargo.toml", "[package]\nname = \"demo\"\n"),
        ("README.md", "# Demo\n\nSome *text*.\n"),
        ("package.json", "{ \"name\": \"demo\" }\n"),
    ]);
    save(&mut driver, "1-welcome");
    driver.git(&["init", "-q", "-b", "main"]);
    driver.git(&["config", "core.autocrlf", "false"]);
    driver.git(&["add", "."]);
    driver.git(&["commit", "-q", "-m", "First"]);
    let edited = source
        .replacen("    pub fn text(&self)", "    /// The whole text.\n    pub fn text(&self)", 1)
        .replacen("next_group: 1,", "next_group: 2,", 2);
    fs::write(driver.path("src/document.rs"), edited).unwrap();
    fs::write(driver.path("src/new.py"), "def hello():\n    return 1\n").unwrap();
    driver.open("README.md");
    driver.open("src/app.tsx");
    driver.open("src/document.rs");
    driver.run(Command::GitRefresh);
    driver.wait_until("changes are marked", |app| {
        app.buffers.iter().any(|buffer| buffer.markers().len() >= 2)
    });
    driver.press(Modifiers::CTRL, Key::G);
    driver.type_text("112");
    driver.press(Modifiers::NONE, Key::Enter);
    driver.run(Command::NewTerminal);
    std::thread::sleep(std::time::Duration::from_secs(3));
    driver.type_text("git status");
    driver.press(Modifiers::NONE, Key::Enter);
    std::thread::sleep(std::time::Duration::from_secs(1));
    driver.step();
    save(&mut driver, "2-editor");

    driver.run(Command::TogglePanel);
    driver.press(Modifiers::CTRL, Key::F);
    driver.type_text("selection");
    driver.press(Modifiers::CTRL | Modifiers::SHIFT, Key::P);
    driver.type_text("git");
    save(&mut driver, "3-palette");
    driver.press(Modifiers::NONE, Key::Escape);

    driver.run(Command::ShowSourceControl);
    driver.run(Command::GitShowChanges);
    driver.wait_until("the comparison is loaded", |_| true);
    save(&mut driver, "4-changes");

    driver.run(Command::FindInFiles);
    driver.type_text("Selection");
    driver.wait_until("matches are found", |app| !app.search.search.results.is_empty());
    driver.run(Command::OpenSettings);
    save(&mut driver, "5-search-settings");

    driver.run(Command::ShowExplorer);
    driver.app().perform(crate::app::action::Action::SetTheme(ThemeKind::HermuxLight));
    driver.open("src/document.rs");
    driver.run(Command::SplitEditor);
    driver.step();
    save(&mut driver, "6-light-split");
    driver.type_text("x");
    driver.run(Command::CloseEditor);
    driver.run(Command::CloseEditor);
    save(&mut driver, "7-dialog");
}

#[test]
#[ignore = "needs a graphics adapter and is judged by eye"]
fn screenshot_of_renaming() {
    let mut driver = Driver::new(&[("shape.rs", "pub fn area(width: f32) -> f32 {\n    width * 2.0\n}\n")]);
    driver.open("shape.rs");
    driver.press(Modifiers::NONE, Key::F2);
    save(&mut driver, "12-rename-without-server");
    let server = FakeServer::install(&mut driver);
    start_rename(&mut driver, 0, 8);
    submit(&mut driver, "fn");
    server.answer(&mut driver, Err("fn is a keyword.".to_owned()));
    save(&mut driver, "13-rename-refused");
}

#[test]
#[ignore = "needs a graphics adapter and is judged by eye"]
fn screenshots_of_extensions() {
    let mut driver = Driver::new(&[("main.go", "package main\n")]);
    let offered = r#"(name: "Rust", version: "1.0.0", description: "Connects Rust files to rust-analyzer")"#;
    driver.offer_extension("rust-language", "1.0.0", offered);
    driver.run(Command::ShowExtensions);
    driver.wait_until("the marketplace is loaded", |app| app.marketplace.find("rust-language").is_some());
    save(&mut driver, "14-no-extensions");
    let servers = r#"language_servers: [(command: "gopls", languages: {"Go": "go"})]"#;
    driver.install_extension("go", &format!(r#"(name: "Go Tools", description: "Renames symbols with gopls", {servers})"#));
    driver.install_extension("broken", r#"(name: 1)"#);
    let row = driver.harness.get_by_label("Go Tools").rect().center();
    driver.harness.hover_at(row);
    driver.step();
    save(&mut driver, "15-extensions");
    let discord = concat!(env!("CARGO_MANIFEST_DIR"), "/../hermux-extensions/discord-presence");
    let read = |name: &str| std::fs::read_to_string(format!("{discord}/{name}")).unwrap();
    let (manifest, readme, changelog) = (read("extension.ron"), read("README.md"), read("CHANGELOG.md"));
    let files = [("extension.ron", manifest.as_str()), ("README.md", &readme), ("CHANGELOG.md", &changelog)];
    driver.offer_extension_files("discord-presence", "9.0.0", &files);
    driver.app().marketplace.reload();
    driver.wait_until("the marketplace is loaded", |app| app.marketplace.find("discord-presence").is_some());
    driver.click("Discord Presence");
    driver.wait_for_label("Settings");
    std::thread::sleep(std::time::Duration::from_millis(500));
    driver.step();
    save(&mut driver, "18-extension-page");
    driver.install_extension("discord-presence", &manifest);
    driver.app().notifications = Default::default();
    let row = driver.harness.get_by_label("Go Tools").rect().center();
    driver.harness.hover_at(row - eframe::egui::vec2(0.0, 22.0));
    driver.step();
    driver.click("Extension Settings");
    save(&mut driver, "19-extension-settings");
}

#[test]
#[ignore = "needs a graphics adapter and is judged by eye"]
fn screenshot_of_an_update() {
    let mut driver = Driver::new(&[("main.rs", "fn main() {}\n")]);
    let _folder = offer_update(&mut driver);
    driver.open("main.rs");
    driver.run(Command::CheckForUpdates);
    driver.wait_until("the update is offered", |app| app.dialog.is_some());
    save(&mut driver, "16-update");
}

/// Renders what docking looks like, during and after dragging.
#[test]
#[ignore = "needs a graphics adapter and is judged by eye"]
fn screenshots_of_docking() {
    let mut driver = Driver::new(&[
        ("src/document.rs", include_str!("../../editor/document.rs")),
        ("README.md", "# Demo\n\nSome *text*.\n"),
        ("Cargo.toml", "[package]\nname = \"demo\"\n"),
    ]);
    for name in ["src/document.rs", "README.md", "Cargo.toml"] {
        driver.open(name);
    }
    driver.run(Command::SplitEditorDown);
    let first_tab = pos2(400.0, 52.0);
    driver.start_drag(first_tab, pos2(1350.0, 250.0));
    save(&mut driver, "8-dragging-a-tab");
    driver.drop_at(pos2(1350.0, 250.0));
    let second_tab = pos2(400.0, 52.0);
    driver.start_drag(second_tab, pos2(1050.0, 52.0));
    save(&mut driver, "9-dragging-into-a-tab-bar");
    driver.drop_at(pos2(1050.0, 52.0));
    driver.run(Command::NewTerminal);
    std::thread::sleep(std::time::Duration::from_secs(2));
    driver.start_drag(pos2(150.0, 52.0), pos2(1380.0, 300.0));
    save(&mut driver, "10-dragging-the-side-bar");
    driver.drop_at(pos2(1380.0, 300.0));
    driver.run(Command::MovePanelLeft);
    save(&mut driver, "11-docked");
}
