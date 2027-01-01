use super::driver::Driver;
use crate::running_windows::{FileToOpen, OpenRequest};

#[test]
fn a_running_window_opens_files_of_its_folder_at_their_place() {
    let mut driver = Driver::new(&[("a.cs", "first\nsecond\n")]);
    let request = |driver: &Driver, line: usize| OpenRequest {
        folder: Some(driver.path("")),
        files: vec![FileToOpen { path: driver.path("a.cs"), place: Some((line, 2)) }],
    };
    for (line, expected) in [(1, (1, 2)), (99, (2, 0))] {
        assert!(driver.hand_over(&request(&driver, line)));
        driver.wait_until("the file is open at its place", |app| {
            let buffer = app.active_buffer_id().and_then(|id| app.buffers.get(id));
            buffer.is_some_and(|buffer| buffer.document.line_and_column(buffer.document.primary().head) == expected)
        });
    }
    assert_eq!(driver.tab_titles(), ["a.cs"]);
}

#[test]
fn a_window_without_the_folder_is_left_alone() {
    let mut driver = Driver::new(&[("a.cs", "")]);
    let elsewhere = tempfile::tempdir().unwrap();
    assert!(!driver.hand_over(&OpenRequest { folder: Some(elsewhere.path().to_path_buf()), files: Vec::new() }));
    assert!(driver.tab_titles().is_empty());
}
