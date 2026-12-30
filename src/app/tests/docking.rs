use eframe::egui::{Key, Modifiers, Pos2, Rect, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};

use super::driver::Driver;
use crate::app::command::Command;
use crate::docking::{DockPanel, Edge};
use crate::ui::editor::editor_id;
use crate::ui::panels::terminal::TerminalPanel;

fn center_of(driver: &Driver, label: &str) -> Pos2 {
    let nodes = driver.harness.query_all_by_label(label);
    let tab = nodes.into_iter().find(|node| node.accesskit_node().role() == eframe::egui::accesskit::Role::Tab);
    tab.expect("the tab is shown").rect().center()
}

fn editor_area(driver: &Driver, group: usize) -> Rect {
    driver.harness.ctx.read_response(editor_id(group)).unwrap().rect
}

fn terminal_area(driver: &Driver) -> Rect {
    driver.harness.ctx.read_response(TerminalPanel::focus_id()).unwrap().rect
}

fn titles_by_group(driver: &mut Driver) -> Vec<Vec<String>> {
    let app = driver.app();
    let title = |id| app.buffers.get(id).unwrap().document.title();
    app.groups
        .iter()
        .map(|group| group.tabs.iter().filter_map(|tab| tab.buffer_id()).map(title).collect())
        .collect()
}

fn use_plain_shell(driver: &mut Driver) {
    driver.app().settings.terminal_shell = if cfg!(windows) { "cmd.exe" } else { "sh" }.to_owned();
}

#[test]
fn tabs_are_dragged_to_an_edge_and_back() {
    let mut driver = Driver::new(&[("a.txt", "a"), ("b.txt", "b")]);
    driver.open("a.txt");
    driver.open("b.txt");
    let area = editor_area(&driver, 0);
    let bottom = pos2(area.center().x, area.bottom() - 20.0);
    let tab = center_of(&driver, "b.txt");
    driver.drag(tab, bottom);
    assert_eq!(titles_by_group(&mut driver), [["a.txt"], ["b.txt"]]);
    assert!(editor_area(&driver, 0).bottom() < editor_area(&driver, 1).top());
    driver.type_text("new ");
    assert_eq!(driver.text(), "new b");

    let (from, to) = (center_of(&driver, "b.txt"), center_of(&driver, "a.txt"));
    driver.drag(from, to - vec2(15.0, 0.0));
    assert_eq!(titles_by_group(&mut driver), [["b.txt", "a.txt"]]);
}

#[test]
fn tabs_change_places_in_their_bar_and_escape_cancels() {
    let mut driver = Driver::new(&[("a.txt", ""), ("long name.txt", ""), ("c.txt", "")]);
    for name in ["a.txt", "long name.txt", "c.txt"] {
        driver.open(name);
    }
    let (first, last) = (center_of(&driver, "a.txt"), center_of(&driver, "c.txt"));
    driver.start_drag(first, last + vec2(10.0, 0.0));
    driver.press(Modifiers::NONE, Key::Escape);
    driver.drop_at(last + vec2(10.0, 0.0));
    assert_eq!(driver.tab_titles(), ["a.txt", "long name.txt", "c.txt"]);
    driver.drag(first, last + vec2(10.0, 0.0));
    assert_eq!(driver.tab_titles(), ["long name.txt", "c.txt", "a.txt"]);
}

#[test]
fn dividers_resize_editor_groups() {
    let mut driver = Driver::new(&[("a.txt", "")]);
    driver.open("a.txt");
    driver.run(Command::SplitEditor);
    let (left, right) = (editor_area(&driver, 0), editor_area(&driver, 1));
    let divider = pos2((left.right() + right.left()) / 2.0, left.center().y);
    driver.drag(divider, divider - vec2(200.0, 0.0));
    let moved = left.right() - editor_area(&driver, 0).right();
    assert!((moved - 200.0).abs() < 2.0, "moved by {moved}");
}

#[test]
fn panels_are_dragged_to_other_edges_and_stay_there() {
    let mut driver = Driver::new(&[("a.txt", "")]);
    use_plain_shell(&mut driver);
    driver.open("a.txt");
    driver.run(Command::ToggleTerminal);
    let editor = editor_area(&driver, 0);
    let side_bar_header = pos2(150.0, 52.0);
    driver.drag(side_bar_header, pos2(1400.0, 400.0));
    assert!(editor_area(&driver, 0).left() < editor.left() - 200.0);

    let terminal = terminal_area(&driver);
    let terminal_header = pos2(terminal.center().x, terminal.top() - 16.0);
    driver.drag(terminal_header, pos2(80.0, 400.0));
    assert!(editor_area(&driver, 0).left() > terminal_area(&driver).right());

    let placement = driver.app().panel_placement;
    assert_eq!(placement.edge(DockPanel::SideBar), Edge::Right);
    assert_eq!(placement.edge(DockPanel::Terminal), Edge::Left);
    driver.restart();
    assert_eq!(driver.app().panel_placement, placement);
}

#[test]
fn the_icons_move_together_with_the_side_bar() {
    let mut driver = Driver::new(&[]);
    let icons = |driver: &Driver| center_of(driver, "Explorer").x;
    let empty_space_below_icons = pos2(icons(&driver), 500.0);
    driver.drag(empty_space_below_icons, pos2(1400.0, 400.0));
    assert_eq!(driver.app().panel_placement.edge(DockPanel::SideBar), Edge::Right);
    assert!(icons(&driver) > 1390.0);
    driver.run(Command::ToggleSidebar);
    assert!(icons(&driver) > 1390.0);
    driver.run(Command::MoveSidebarLeft);
    assert!(icons(&driver) < 50.0);
}

#[test]
fn many_groups_fit_into_a_small_window() {
    let mut driver = Driver::new(&[("a.rs", &"fn main() {}\n".repeat(300))]);
    use_plain_shell(&mut driver);
    driver.open("a.rs");
    driver.run(Command::ToggleTerminal);
    driver.run(Command::MovePanelRight);
    driver.harness.set_size(vec2(640.0, 400.0));
    for _ in 0..6 {
        driver.run(Command::SplitEditor);
        driver.run(Command::SplitEditorDown);
    }
    for command in [Command::MovePanelToTop, Command::MovePanelLeft, Command::MovePanelToBottom] {
        driver.run(command);
    }
    assert_eq!(driver.app().groups.len(), 13);
}
