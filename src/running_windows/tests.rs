use std::path::PathBuf;
use std::time::{Duration, Instant};

use tempfile::TempDir;

use super::*;

fn request(folder: Option<&str>, file: &str) -> OpenRequest {
    OpenRequest {
        folder: folder.map(PathBuf::from),
        files: vec![FileToOpen { path: file.into(), place: Some((3, 1)) }],
    }
}

fn window(parent: &TempDir, folder: &str) -> WindowInbox {
    let inbox = WindowInbox::open(parent.path(), || {}).unwrap();
    inbox.show_folder(Some(Path::new(folder))).unwrap();
    inbox
}

fn received(inbox: &WindowInbox) -> Vec<OpenRequest> {
    let started = Instant::now();
    loop {
        let requests = inbox.poll();
        if !requests.is_empty() || started.elapsed() > Duration::from_secs(5) {
            return requests;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn requests_reach_the_window_with_the_folder() {
    let parent = tempfile::tempdir().unwrap();
    let (game, other) = (window(&parent, "/game"), window(&parent, "/game-tools"));
    let by_folder = request(Some("/game"), "/elsewhere/a.cs");
    let by_file = request(None, "/game/Assets/a.cs");
    for request in [by_folder, by_file] {
        assert!(hand_over(parent.path(), &request));
        assert_eq!(received(&game), [request]);
    }
    assert!(other.poll().is_empty());
}

#[test]
fn requests_for_other_folders_or_closed_windows_are_not_handed_over() {
    let parent = tempfile::tempdir().unwrap();
    let game = window(&parent, "/game");
    assert!(!hand_over(parent.path(), &request(Some("/other"), "/game/a.cs")));
    assert!(!hand_over(parent.path(), &request(None, "/other/a.cs")));
    drop(game);
    assert!(!hand_over(parent.path(), &request(Some("/game"), "/game/a.cs")));
    assert_eq!(parent.path().read_dir().unwrap().count(), 0);
}

#[test]
fn a_window_that_does_not_react_is_given_up() {
    let parent = tempfile::tempdir().unwrap();
    let hanging = crate::program_folder::ProgramFolder::create(parent.path()).unwrap();
    let state = WindowState { folder: Some("/game".into()) };
    std::fs::write(hanging.path().join(WINDOW_NAME), serde_json::to_vec(&state).unwrap()).unwrap();
    assert!(!hand_over(parent.path(), &request(Some("/game"), "/game/a.cs")));
    let left = hanging.path().read_dir().unwrap().flatten().filter(|file| is_request(&file.path())).count();
    assert_eq!(left, 0);
}
