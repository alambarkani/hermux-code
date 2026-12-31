use std::time::{Duration, Instant};

use eframe::egui::epaint::text::MissingGlyphPolicy;
use eframe::egui::{Key, Modifiers, Pos2, Rect, vec2};

use super::driver::Driver;
use super::screenshots::save;
use crate::app::action::Action;
use crate::app::command::Command;
use crate::editor::selection::Selection;
use crate::language::problems::{FileProblems, Problem, Severity};
use crate::language::text::TextPosition;
use crate::theme::ThemeKind;
use crate::ui::editor::editor_id;

const LINE_HEIGHT: f32 = 20.0;

fn head(driver: &mut Driver) -> usize {
    let app = driver.app();
    let id = app.active_buffer_id().unwrap();
    app.buffers.get(id).unwrap().document.primary().head
}

fn set_cursor(driver: &mut Driver, offset: usize) {
    let app = driver.app();
    let id = app.active_buffer_id().unwrap();
    app.buffers.get_mut(id).unwrap().document.set_selection(Selection::caret(offset));
    driver.step();
}

fn editor_rect(driver: &Driver) -> Rect {
    driver.harness.ctx.read_response(editor_id(0)).unwrap().rect
}

fn click_at(driver: &mut Driver, position: Pos2) {
    driver.harness.drag_at(position);
    driver.harness.step();
    driver.drop_at(position);
}

fn numbered_words(count: usize) -> String {
    (0..count).map(|number| format!("w{number:03} ")).collect()
}

#[test]
fn long_lines_continue_in_rows_that_the_cursor_and_the_mouse_follow() {
    let text = format!("{}\nlast", numbered_words(100));
    let mut driver = Driver::new(&[("a.txt", &text)]);
    driver.open("a.txt");
    driver.press(Modifiers::NONE, Key::ArrowDown);
    assert_eq!(head(&mut driver), 501, "without wrapping, the next row is the next line");
    set_cursor(&mut driver, 2);

    driver.press(Modifiers::ALT, Key::Z);
    assert!(driver.app().settings.word_wrap);
    driver.press(Modifiers::NONE, Key::ArrowDown);
    let below = head(&mut driver);
    assert!((50..500).contains(&below) && below % 5 == 2, "{below}");
    let row_length = below - 2;
    driver.press(Modifiers::NONE, Key::End);
    assert_eq!(head(&mut driver), 2 * row_length - 1);
    driver.press(Modifiers::NONE, Key::Home);
    assert_eq!(head(&mut driver), row_length);

    let text_start = editor_rect(&driver).min + vec2(66.0, 0.0);
    click_at(&mut driver, text_start + vec2(20.0, LINE_HEIGHT * 1.5));
    assert!((row_length..row_length + 6).contains(&head(&mut driver)), "{}", head(&mut driver));
    // Behind the end of a row, the cursor stays in that row.
    let far_right = editor_rect(&driver).right() - 140.0;
    click_at(&mut driver, Pos2::new(far_right, text_start.y + LINE_HEIGHT * 0.5));
    assert_eq!(head(&mut driver), row_length - 1);

    driver.type_text("!");
    assert_eq!(driver.text().find('!'), Some(row_length - 1));
    driver.press(Modifiers::ALT, Key::Z);
    driver.press(Modifiers::NONE, Key::ArrowDown);
    assert_eq!(head(&mut driver), driver.text().len());
}

#[test]
fn views_of_different_widths_wrap_the_same_document_on_their_own() {
    let text = numbered_words(400) + "\nend";
    let mut driver = Driver::new(&[("a.txt", &text)]);
    driver.open("a.txt");
    driver.run(Command::ToggleWordWrap);
    let row_length = |driver: &mut Driver| {
        set_cursor(driver, 0);
        driver.press(Modifiers::NONE, Key::ArrowDown);
        head(driver)
    };
    let wide = row_length(&mut driver);
    driver.run(Command::SplitEditor);
    let narrow = row_length(&mut driver);
    assert!(narrow < wide, "{narrow} {wide}");
    driver.press(Modifiers::CTRL, Key::A);
    driver.type_text("x");
    driver.press(Modifiers::CTRL, Key::Num1);
    driver.press(Modifiers::CTRL, Key::End);
    driver.type_text("y");
    assert_eq!(driver.text(), "xy");
    driver.press(Modifiers::CTRL, Key::Z);
    driver.press(Modifiers::CTRL, Key::Z);
    assert_eq!(driver.text(), text);
}

#[test]
fn turning_wrapping_on_and_off_keeps_the_place_in_the_file() {
    let text = format!("{}\n", numbered_words(100)).repeat(300);
    let mut driver = Driver::new(&[("a.txt", &text)]);
    driver.open("a.txt");
    driver.press(Modifiers::CTRL, Key::G);
    driver.type_text("200");
    driver.press(Modifiers::NONE, Key::Enter);
    let first_line = |driver: &mut Driver| {
        let view = &driver.app().groups.active_tab().unwrap().view;
        view.first_visible_line(LINE_HEIGHT)
    };
    let before = first_line(&mut driver);
    assert!(before > 150);
    driver.run(Command::ToggleWordWrap);
    assert_eq!(first_line(&mut driver), before);
    driver.run(Command::ToggleWordWrap);
    assert_eq!(first_line(&mut driver), before);
}

#[test]
fn a_file_of_one_huge_line_stays_usable() {
    let mut driver = Driver::new(&[("a.txt", &numbered_words(400_000))]);
    driver.open("a.txt");
    driver.run(Command::ToggleWordWrap);
    driver.press(Modifiers::CTRL, Key::End);
    let started = Instant::now();
    driver.type_text("end");
    assert!(driver.text().ends_with("w399999 end"));
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
}

#[test]
#[ignore = "needs a graphics adapter and is judged by eye"]
fn screenshots_of_word_wrap() {
    let comment = "// A long comment explains something that does not fit into one row, so it goes on below, \
                   lined up with its start, and the selection and 漢字漢字 follow it.";
    let source = format!(
        "fn main() {{\n    let short = 1;\n    if short > 0 {{\n        {comment}\n        \
         let result = compute(short, \"a long text that goes on and on until the row ends\", other_value).unwrap_or_default();\n    }}\n}}\n"
    );
    let mut driver = Driver::new(&[("wrap.rs", &source), ("other.txt", "other\n")]);
    driver.harness.ctx.set_missing_glyph_policy(MissingGlyphPolicy::Tofu);
    driver.git(&["init", "-q", "-b", "main"]);
    driver.git(&["add", "."]);
    driver.git(&["commit", "-q", "-m", "First"]);
    driver.open("wrap.rs");
    driver.run(Command::GitRefresh);
    driver.run(Command::SplitEditor);
    driver.run(Command::ToggleWordWrap);
    driver.wait_until("Git has answered", |app| app.folder.as_ref().unwrap().repository.has_loaded());
    let start = source.find("let result").unwrap();
    // The comment has eight bytes more than characters.
    set_cursor(&mut driver, start - 8);
    driver.type_text("/**/ ");
    let app = driver.app();
    let id = app.active_buffer_id().unwrap();
    let buffer = app.buffers.get_mut(id).unwrap();
    let at = |column| TextPosition { line: 4, column };
    let problem = Problem {
        start: at(30),
        end: at(120),
        severity: Severity::Error,
        message: "mismatched types".to_owned(),
        origin: "test".to_owned(),
    };
    let file = FileProblems { path: "wrap.rs".into(), text: buffer.document.rope().clone(), problems: vec![problem] };
    let version = buffer.problems_version();
    buffer.set_problems(version, Some(&file));
    let comment_start = buffer.document.line_start(3) + 25;
    buffer.document.set_selection(Selection::new(comment_start, comment_start + 100));
    std::thread::sleep(Duration::from_millis(500));
    driver.step();
    save(&mut driver, "20-word-wrap");
    driver.app().perform(Action::SetTheme(ThemeKind::HermuxLight));
    driver.step();
    save(&mut driver, "21-word-wrap-light");
}
