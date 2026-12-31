use eframe::egui::{Key, Modifiers, Role};
use egui_kittest::kittest::Queryable;

use super::driver::Driver;
use crate::app::command::Command;
use super::renaming::{start_rename, submit};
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
fn the_side_bar_lists_extensions_with_their_language_servers() {
    let mut driver = Driver::new(&[("a.rs", "fn a() {}\n")]);
    driver.press(Modifiers::CTRL | Modifiers::SHIFT, Key::X);
    assert_eq!(driver.app().side_view, SideView::Extensions);
    assert!(driver.has_label("Open Extensions Folder"));
    driver.install_extension(
        "rusty",
        r#"(name: "Rusty", language_servers: [(command: "ra", languages: {"Rust": "rust"})])"#,
    );
    driver.install_extension("odd", "{");
    assert!(driver.has_label("Rusty") && driver.has_label("ra") && driver.has_label("odd"));
    driver.click("Rusty");
    assert!(!driver.has_label("ra"));
    driver.click("Rusty");
    assert!(driver.has_label("ra"));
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
    driver.click("Rusty");
    assert!(driver.app().dialog.as_ref().is_some_and(|dialog| dialog.title == "Install Rusty 1.0.0?"));
    driver.click("Cancel");
    assert!(driver.app().extensions.is_empty());
    driver.click("Rusty");
    driver.click("Install");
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
