use eframe::egui::{Key, Modifiers, Role};
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use super::driver::Driver;
use crate::app::HermuxApp;
use crate::app::command::Command;
use super::renaming::{start_rename, submit};
use crate::language::tokens::TokenKind;
use crate::ui::activity_bar::SideView;

#[test]
fn installed_extensions_survive_a_restart_and_broken_ones_are_reported() {
    let mut driver = Driver::new(&[("a.rs", "fn a() {}\n")]);
    driver.install_extension(
        "test",
        r#"(name: "Rusty", language_servers: [(command: "bin/missing", languages: {"Rust": "rust"})])"#,
    );
    let texts = |driver: &mut Driver| driver.app().notifications.texts().join("\n");
    assert!(texts(&mut driver).contains("Loaded extensions: Rusty."));
    driver.restart();
    assert!(driver.app().language_servers.for_language("Rust").is_some());
    driver.open("a.rs");
    start_rename(&mut driver, 0, 3);
    submit(&mut driver, "b");
    driver.wait_until("the missing program is reported", |app| {
        app.symbol_rename.as_ref().is_some_and(|rename| rename.error() == Some("The language server bin/missing is not installed."))
    });
    driver.install_extension("test", "{");
    assert!(texts(&mut driver).contains("could not be loaded"));
    assert!(driver.app().language_servers.for_language("Rust").is_none());
}

#[test]
fn reloading_tells_what_was_ignored_in_a_manifest() {
    let mut driver = Driver::new(&[]);
    driver.install_extension("test", r#"(name: "Rusty", colour: "red")"#);
    let texts = driver.app().notifications.texts().join("\n");
    assert!(texts.contains("Parts of the extension Rusty were ignored. It has an unknown field \"colour\"."), "{texts}");
    assert!(texts.contains("Loaded extensions: Rusty."));
}

#[test]
fn the_side_bar_lists_extensions_and_opens_their_pages() {
    let mut driver = Driver::new(&[("a.rs", "fn a() {}\n")]);
    driver.press(Modifiers::CTRL | Modifiers::SHIFT, Key::X);
    assert_eq!(driver.app().side_view, SideView::Extensions);
    assert!(driver.has_label("Open Extensions Folder"));
    driver.install_extension(
        "rusty",
        r#"(name: "Rusty", language_servers: [(command: "ra", languages: {"Rust": "rust"})])"#,
    );
    driver.install_extension("odd", "{");
    assert!(driver.has_label("Rusty") && driver.has_label("odd"));
    driver.click("Rusty");
    assert!(driver.has_label("Starts ra as language server for Rust"));
    driver.click("odd");
    assert_eq!(driver.text(), "{");
    driver.harness.get_by_role_and_label(Role::Tab, "Extensions").click();
    driver.step();
    assert!(!driver.has_label("Rusty"));
}

const LISTED_MANIFEST: &str =
    r#"(name: "Rusty", version: "1.0.0", language_servers: [(command: "ra", languages: {"Rust": "rust"})])"#;

fn hover(driver: &mut Driver, label: &str) {
    let row = driver.harness.get_by_label(label).rect().center();
    driver.harness.hover_at(row);
    driver.step();
}

fn wait_for_message(driver: &mut Driver, message: &str) {
    driver.wait_until(message, |app| app.notifications.texts().iter().any(|text| text.contains(message)));
}

#[test]
fn extensions_are_installed_updated_and_uninstalled_from_the_side_bar() {
    let mut driver = Driver::new(&[("a.rs", "fn a() {}\n")]);
    driver.offer_extension("rusty", "1.0.0", LISTED_MANIFEST);
    driver.run(Command::ShowExtensions);
    driver.wait_until("the marketplace is loaded", |app| app.marketplace.find("rusty").is_some());
    hover(&mut driver, "Rusty");
    driver.click("Install");
    assert!(driver.app().dialog.as_ref().is_some_and(|dialog| dialog.title == "Install Rusty 1.0.0?"));
    driver.click("Cancel");
    assert!(driver.app().extensions.is_empty());
    hover(&mut driver, "Rusty");
    driver.click("Install");
    driver.click_last("Install");
    wait_for_message(&mut driver, "Installed Rusty 1.0.0.");
    assert!(driver.app().language_servers.for_language("Rust").is_some());

    driver.offer_extension("rusty", "1.1.0", &LISTED_MANIFEST.replace("1.0.0", "1.1.0"));
    driver.app().marketplace.reload();
    driver.wait_until("the new version is listed", |app| {
        app.marketplace.update_for(&app.extensions.extensions[0]).is_some()
    });
    hover(&mut driver, "Rusty");
    driver.click("Update to 1.1.0");
    wait_for_message(&mut driver, "Installed Rusty 1.1.0.");
    hover(&mut driver, "Rusty");
    driver.click("Uninstall");
    wait_for_message(&mut driver, "Uninstalled Rusty.");
    assert!(driver.app().extensions.is_empty());
    assert!(driver.app().language_servers.for_language("Rust").is_none());
}

#[test]
fn extensions_for_a_newer_editor_cannot_be_installed() {
    let mut driver = Driver::new(&[]);
    let manifest = r#"(name: "Rusty", minimum_editor_version: "999.0.0")"#;
    driver.offer_extension("rusty", "1.0.0", manifest);
    driver.run(Command::ShowExtensions);
    driver.wait_until("the marketplace is loaded", |app| app.marketplace.find("rusty").is_some());
    hover(&mut driver, "Rusty");
    assert!(!driver.has_label("Install"));
    driver.click("Rusty");
    let obstacle = format!("It needs HermuxCode 999.0.0 or newer. This is version {}.", env!("CARGO_PKG_VERSION"));
    assert!(driver.has_label(&obstacle) && !driver.has_label("Install"));
}

#[test]
#[ignore = "needs gopls and Go, and may time out until Go has filled its cache"]
fn gopls_renames_only_the_meant_variable() {
    let mut driver = Driver::new(&[
        ("go.mod", "module example.com/shapes\n\ngo 1.21\n"),
        ("area.go", "package main\n\nfunc Area(size int) int {\n\tif size > 1 {\n\t\tsize := 2\n\t\treturn size\n\t}\n\treturn size\n}\n"),
        ("main.go", "package main\r\n\r\nfunc main() {\r\n\tsize := 3\r\n\t/* 😀 */ println(Area(size))\r\n}\r\n"),
    ]);
    driver.install_extension(
        "test",
        r#"(name: "Go", language_servers: [(command: "gopls", languages: {"Go": "go"})])"#,
    );
    driver.open("area.go");
    let rename = |driver: &mut Driver, line, column, name: &str| {
        start_rename(driver, line, column);
        submit(driver, name);
        driver.wait_until("gopls has answered", |app| {
            app.symbol_rename.as_ref().is_none_or(|rename| rename.error().is_some())
        });
        assert_eq!(driver.app().symbol_rename.as_ref().and_then(|rename| rename.error()), None);
    };
    rename(&mut driver, 2, 11, "length");
    let renamed = "package main\n\nfunc Area(length int) int {\n\tif length > 1 {\n\t\tsize := 2\n\t\treturn size\n\t}\n\treturn length\n}\n";
    assert_eq!(driver.text(), renamed);
    rename(&mut driver, 2, 6, "Surface");
    assert!(driver.read("main.go").contains("/* 😀 */ println(Surface(size))\r\n"));
    // The closed file has just been written, which gopls has to know for the next positions.
    rename(&mut driver, 2, 6, "Extent");
    assert!(driver.read("main.go").contains("/* 😀 */ println(Extent(size))\r\n"));
    start_rename(&mut driver, 2, 6);
    submit(&mut driver, "func");
    driver.wait_until("gopls refuses the keyword", |app| {
        app.symbol_rename.as_ref().is_some_and(|rename| rename.error().is_some())
    });
    driver.press(Modifiers::NONE, Key::Escape);
}

#[test]
fn the_page_of_an_offered_extension_shows_its_documents() {
    let mut driver = Driver::new(&[]);
    let manifest = r#"(name: "Rusty", description: "Knows Rust")"#;
    let files = [("extension.ron", manifest), ("README.md", "# Usage\n\nPress a key."), ("CHANGELOG.md", "First version")];
    driver.offer_extension_files("rusty", "1.0.0", &files);
    driver.run(Command::ShowExtensions);
    driver.wait_until("the marketplace is loaded", |app| app.marketplace.find("rusty").is_some());
    driver.click("Rusty");
    driver.wait_for_label("Press a key.");
    assert!(driver.has_label("1.0.0 · Not installed") && !driver.has_label("First version"));
    driver.click("Changelog");
    assert!(driver.has_label("First version") && !driver.has_label("Press a key."));
    driver.click_last("Settings");
    assert!(driver.has_label("Install this extension to change its settings."));
}

const MANIFEST_WITH_SETTINGS: &str = r#"(
    name: "Shower",
    background_programs: [(command: "bin/missing", settings: {"id": "x"})],
    settings: [
        (key: "show", title: "Show Files", default: true),
        (key: "title", title: "Title", default: "Editor"),
    ],
)"#;

fn sent_settings(driver: &mut Driver) -> Value {
    let app = driver.app();
    app.extensions.extensions[0].configured_programs(&app.extension_settings)[0].settings.clone()
}

#[test]
fn settings_of_extensions_are_changed_on_their_page_and_survive_a_restart() {
    let mut driver = Driver::new(&[]);
    driver.install_extension("shower", MANIFEST_WITH_SETTINGS);
    driver.run(Command::ShowExtensions);
    hover(&mut driver, "Shower");
    driver.click("Extension Settings");
    assert!(driver.has_label("Show Files"));
    assert_eq!(sent_settings(&mut driver), json!({"id": "x", "show": true, "title": "Editor"}));

    driver.click("On");
    assert_eq!(sent_settings(&mut driver)["show"], false);

    driver.harness.get_by_role(Role::TextInput).click();
    driver.step();
    driver.press(Modifiers::CTRL | Modifiers::COMMAND, Key::A);
    driver.type_text("Code");
    assert_eq!(sent_settings(&mut driver)["title"], "Editor", "typing is not finished");
    driver.press(Modifiers::NONE, Key::Enter);
    assert_eq!(sent_settings(&mut driver)["title"], "Code");

    driver.restart();
    assert_eq!(sent_settings(&mut driver), json!({"id": "x", "show": false, "title": "Code"}));
    driver.run(Command::ShowExtensions);
    hover(&mut driver, "Shower");
    driver.click("Extension Settings");
    driver.click("Reset to Defaults");
    assert_eq!(sent_settings(&mut driver), json!({"id": "x", "show": true, "title": "Editor"}));
}

#[test]
fn an_extension_that_was_added_meanwhile_is_not_installed_again() {
    let mut driver = Driver::new(&[]);
    driver.offer_extension("rusty", "1.0.0", LISTED_MANIFEST);
    driver.run(Command::ShowExtensions);
    driver.wait_until("the marketplace is loaded", |app| app.marketplace.find("rusty").is_some());
    driver.write_extension("rusty", LISTED_MANIFEST);
    hover(&mut driver, "Rusty");
    driver.click("Install");
    wait_for_message(&mut driver, "This extension is already installed.");
    assert!(driver.app().dialog.is_none());
    assert!(driver.app().language_servers.for_language("Rust").is_some());
}

/// Uses the extension from the repository next to this one, with the rust-analyzer in it.
pub fn install_rust_extension(driver: &mut Driver) {
    install_official_extension(driver, "rust-language");
}

/// The manifest refers to the `bin` folder of the repository, which is too large to copy for every test.
pub fn install_official_extension(driver: &mut Driver, name: &str) {
    let extension = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../hermux-extensions").join(name);
    let folder = extension.to_string_lossy().replace('\\', "/");
    let manifest = std::fs::read_to_string(extension.join("extension.ron")).unwrap();
    // The next version of the editor is tested before it has its number.
    let lines = manifest.lines().filter(|line| !line.contains("minimum_editor_version"));
    let manifest: String = lines.map(|line| format!("{line}\n")).collect();
    let manifest = manifest.replace("\"bin/", &format!("\"{folder}/bin/")).replace("{extension}", &folder);
    driver.install_extension(name, &manifest);
}

#[test]
#[ignore = "needs the Rust extension next to this repository, with its rust-analyzer"]
fn rust_analyzer_decides_on_the_colors_of_words() {
    let mut driver = Driver::new(&[
        ("Cargo.toml", "[package]\nname = \"shapes\"\nedition = \"2024\"\n\n[workspace]\n"),
        ("src/main.rs", include_str!("colored_code.rs.txt")),
    ]);
    install_rust_extension(&mut driver);
    driver.open("src/main.rs");
    driver.wait_until("the status bar shows that rust-analyzer loads", |app| {
        app.server_activities.values().any(|activity| activity.starts_with("Rust: "))
    });
    let color_of = |app: &HermuxApp, line: usize, word: &str| {
        let buffer = app.buffers.iter().next().unwrap();
        let start = buffer.document.line_text(line).find(word).unwrap();
        buffer.spans(line).iter().find(|span| span.end > start).map(|span| span.color)
    };
    let kind_color = |app: &HermuxApp, kind| app.theme.code.kind_color(kind);
    driver.wait_until("rust-analyzer has classified the code", |app| {
        color_of(app, 11, "unknown_name") == kind_color(app, TokenKind::Unrecognized)
    });
    driver.harness.render().unwrap().save("target/screenshots/semantic.png").unwrap();
    for (line, word, kind) in [
        (3, "size", TokenKind::Property),
        (7, "area", TokenKind::Method),
        (7, "self", TokenKind::Keyword),
        (7, "by", TokenKind::Parameter),
        (7, "u32", TokenKind::Type),
        (10, "main", TokenKind::Function),
        (11, "println", TokenKind::Macro),
        (12, "lett", TokenKind::Unrecognized),
        (13, "MAX", TokenKind::Constant),
    ] {
        assert_eq!(color_of(driver.app(), line, word), kind_color(driver.app(), kind), "{word}");
    }
    driver.wait_until("rust-analyzer has nothing left to do", |app| app.server_activities.is_empty());
    driver.run(Command::CloseEditor);
    driver.open("src/main.rs");
    assert_eq!(color_of(driver.app(), 11, "unknown_name"), kind_color(driver.app(), TokenKind::Unrecognized));
}
