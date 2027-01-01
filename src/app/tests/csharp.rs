//! Checks the C# extension with its real language server. Needs the repository `hermux-extensions`
//! next to this one after running its `bundle-csharp-ls.ps1`, and the .NET SDK:
//! `cargo test csharp_ -- --ignored`

use eframe::egui::{Color32, Key, Modifiers};

use super::code_assist::{cursor_center, ctrl_click, move_cursor, press};
use super::code_changes::{wait_for_quick_fix, wait_for_references};
use super::driver::Driver;
use super::extensions::install_official_extension;
use super::screenshots;
use crate::app::HermuxApp;
use crate::app::command::Command;
use crate::language::problems::Severity;
use crate::language::tokens::TokenKind;

const PROJECT: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net11.0</TargetFramework>
    <ImplicitUsings>enable</ImplicitUsings>
  </PropertyGroup>
</Project>
"#;

const SHAPE: &str = "namespace Shapes;

class Shape
{
    private readonly int size = 2;

    /// <summary>How much it covers.</summary>
    public int Area(int by, string name) => size * by + name.Length;
}
";

/// Shaped like those of Unity's own package for code editors, whose output folder is often emptied.
const UNITY_PROJECT: &str = r#"<Project>
  <PropertyGroup>
    <BaseIntermediateOutputPath>Temp\obj\$(MSBuildProjectName)</BaseIntermediateOutputPath>
  </PropertyGroup>
  <Import Project="Sdk.props" Sdk="Microsoft.NET.Sdk" />
  <PropertyGroup>
    <EnableDefaultItems>false</EnableDefaultItems>
    <TargetFramework>netstandard2.1</TargetFramework>
  </PropertyGroup>
  <ItemGroup>
    <Compile Include="Assets\Shape.cs" />
    <Compile Include="Assets\Player.cs" />
  </ItemGroup>
  <Import Project="Sdk.targets" Sdk="Microsoft.NET.Sdk" />
</Project>
"#;

fn open_program(program: &str) -> Driver {
    let mut driver = Driver::new(&[("Shapes.csproj", PROJECT), ("Shape.cs", SHAPE), ("Program.cs", program)]);
    install_official_extension(&mut driver, "csharp-language");
    driver.open("Program.cs");
    driver
}

pub(super) fn color_of(app: &HermuxApp, line: usize, word: &str) -> Option<Color32> {
    let buffer = app.buffers.iter().next().unwrap();
    let start = buffer.document.line_text(line).find(word).unwrap();
    buffer.spans(line).iter().find(|span| span.end > start).map(|span| span.color)
}

/// Without the server, the namespace in the first line is colored like a type.
fn wait_for_project(driver: &mut Driver) {
    driver.wait_until("the code is classified", |app| {
        color_of(app, 0, "Shapes") == app.theme.code.kind_color(TokenKind::Namespace)
    });
}

#[test]
#[ignore = "needs the C# extension next to this repository, with its csharp-ls, and the .NET SDK"]
fn csharp_ls_helps_with_writing_code() {
    let mut driver = open_program("using Shapes;\n\nvar shape = new Shape();\n\n");
    wait_for_project(&mut driver);
    move_cursor(&mut driver, 3, 0);
    for typed in ["s", "h", "a", "p", "e", "."] {
        driver.type_text(typed);
    }
    driver.wait_until("members are suggested", |app| app.code_assist.suggested_labels().contains(&"Area"));
    driver.type_text("A");
    driver.wait_until("the method is suggested first", |app| {
        app.code_assist.suggested_labels().first() == Some(&"Area")
    });
    screenshots::save(&mut driver, "csharp-suggestions");
    press(&mut driver, Key::Enter);
    driver.type_text("(");
    driver.wait_until("the first parameter is hinted", |app| app.code_assist.shown_parameter() == Some("int by"));
    driver.type_text("3, ");
    driver.wait_until("the second parameter is hinted", |app| {
        app.code_assist.shown_parameter() == Some("string name")
    });
    screenshots::save(&mut driver, "csharp-parameters");
    press(&mut driver, Key::Escape);
    assert!(driver.text().contains("\nshape.Area(3, "), "{}", driver.text());

    move_cursor(&mut driver, 3, 8);
    let method = cursor_center(&driver);
    driver.harness.hover_at(method);
    driver.wait_until("the method is explained", |app| app.code_assist.is_explaining());
    screenshots::save(&mut driver, "csharp-explanation");
    ctrl_click(&mut driver, method);
    driver.wait_until("the definition is opened", |app| app.buffers.iter().count() == 2);
    assert!(driver.text().contains("How much it covers."));
}

#[test]
#[ignore = "needs the C# extension next to this repository, with its csharp-ls, and the .NET SDK"]
fn csharp_ls_loads_unity_projects_without_searching_or_restoring_them() {
    let mut driver = Driver::new(&[
        ("ProjectSettings/ProjectVersion.txt", "m_EditorVersion: 6000.0.0f1\n"),
        ("Game.csproj", UNITY_PROJECT),
        ("Assets/Shape.cs", SHAPE),
        ("Assets/Player.cs", "using Shapes;\n\nclass Player\n{\n    Shape shape;\n}\n"),
    ]);
    install_official_extension(&mut driver, "csharp-language");
    driver.open("Assets/Player.cs");
    wait_for_project(&mut driver);
    move_cursor(&mut driver, 4, 6);
    let class = cursor_center(&driver);
    ctrl_click(&mut driver, class);
    driver.wait_until("the definition is opened", |app| app.buffers.iter().count() == 2);
    assert!(driver.text().contains("How much it covers."));
    assert!(!driver.path("Temp/obj/Game/project.assets.json").exists());
}

#[test]
#[ignore = "needs the C# extension next to this repository, with its csharp-ls, and the .NET SDK"]
fn csharp_ls_reports_and_fixes_mistakes() {
    let mut driver = open_program("using Shapes;\n\nvar shape = new Shape();\nint wrong = \"text\";\nRegex? pattern = null;\n");
    driver.wait_until("both mistakes are reported", |app| app.problems.count(Severity::Error) == 2);
    screenshots::save(&mut driver, "csharp-problems");
    move_cursor(&mut driver, 4, 2);
    wait_for_quick_fix(&mut driver, "using System.Text.RegularExpressions;");
    driver.click("using System.Text.RegularExpressions;");
    driver.wait_until("the namespace is imported", |app| {
        let text = app.buffers.iter().next().unwrap().document.text();
        text.contains("using System.Text.RegularExpressions;\n") && !text.contains('\r')
    });
    driver.wait_until("one mistake is left", |app| app.problems.count(Severity::Error) == 1);
}

#[test]
#[ignore = "needs the C# extension next to this repository, with its csharp-ls, and the .NET SDK"]
fn csharp_ls_finds_references_formats_and_classifies() {
    let mut driver =
        open_program("using Shapes;\n\nvar shape = new Shape();\nint   area=shape.Area(1, \"a\\n\");\nConsole.WriteLine(area);\n");
    wait_for_project(&mut driver);
    for (line, word, kind) in [
        (0, "using", TokenKind::Keyword),
        (3, "Area", TokenKind::Method),
        (3, "1", TokenKind::Number),
        (4, "Console", TokenKind::Type),
        (4, "area", TokenKind::Variable),
    ] {
        let expected = driver.app().theme.code.kind_color(kind);
        assert_eq!(color_of(driver.app(), line, word), expected, "{word}");
    }
    move_cursor(&mut driver, 3, 18);
    wait_for_references(&mut driver, 2);
    driver.press(Modifiers::SHIFT | Modifiers::ALT, Key::F);
    driver.wait_until("the code is formatted", |app| {
        app.buffers.iter().next().unwrap().document.text().contains("\nint area = shape.Area(1, ")
    });
    driver.run(Command::Save);
    assert!(!driver.read("Program.cs").contains('\r'));
}
