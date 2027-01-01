use eframe::egui::Key;

use super::code_assist::{cursor_center, move_cursor, press};
use super::csharp::color_of;
use super::driver::Driver;
use super::extensions::install_official_extension;
use super::screenshots;
use crate::language::tokens::TokenKind;

const PROJECT: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net11.0</TargetFramework>
  </PropertyGroup>
</Project>
"#;
/// Stands in for the library, which needs a Unity installation.
const ENGINE: &str = "namespace UnityEngine;\n\npublic class Collision { }\n\npublic class MonoBehaviour { public bool enabled; }\n";
const PLAYER: &str = "using UnityEngine;\n\npublic class Player : MonoBehaviour\n{\n    private bool OnCooldown() => enabled;\n\n    \n}\n";

#[test]
#[ignore = "needs the C# and Unity extensions next to this repository, with their programs, and the .NET SDK"]
fn unity_messages_join_what_csharp_ls_knows() {
    let mut driver = Driver::new(&[
        ("ProjectSettings/ProjectVersion.txt", "m_EditorVersion: 6000.6.8f1\n"),
        ("Game.csproj", PROJECT),
        ("Assets/Engine.cs", ENGINE),
        ("Assets/Player.cs", PLAYER),
    ]);
    install_official_extension(&mut driver, "unity");
    install_official_extension(&mut driver, "csharp-language");
    driver.open("Assets/Player.cs");

    driver.wait_until("only csharp-ls is still loading", |app| {
        let is_busy = |name: &str| app.server_activities.values().any(|activity| activity.starts_with(name));
        is_busy("C#: ") && !is_busy("Unity: ")
    });
    // The messages have to appear without waiting for the project.
    move_cursor(&mut driver, 6, 4);
    for typed in ["O", "n", "C"] {
        driver.type_text(typed);
    }
    driver.wait_until("messages are suggested", |app| {
        app.code_assist.suggested_labels().contains(&"OnCollisionEnter")
    });
    screenshots::save(&mut driver, "unity-suggestions");
    driver.type_text("ollisionEnter");
    driver.wait_until("the message is suggested first", |app| {
        app.code_assist.suggested_labels().first() == Some(&"OnCollisionEnter")
    });
    press(&mut driver, Key::Enter);
    let method = "    private void OnCollisionEnter(Collision collision)\n    {\n        \n    }\n";
    assert!(driver.text().contains(method), "{}", driver.text());

    driver.wait_until("the project is loaded", |app| {
        color_of(app, 0, "UnityEngine") == app.theme.code.kind_color(TokenKind::Namespace)
    });
    for typed in ["e", "n", "a", "b"] {
        driver.type_text(typed);
    }
    driver.wait_until("members are suggested", |app| app.code_assist.suggested_labels().contains(&"enabled"));
    press(&mut driver, Key::Escape);

    move_cursor(&mut driver, 6, 20);
    let name = cursor_center(&driver);
    driver.harness.hover_at(name);
    driver.wait_until("the message is explained", |app| app.code_assist.is_explaining());
    screenshots::save(&mut driver, "unity-explanation");
}
