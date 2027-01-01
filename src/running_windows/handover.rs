use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use super::{OpenRequest, REQUEST_EXTENSION, WINDOW_NAME, WindowState};
use crate::atomic_file;
use crate::program_folder::ProgramFolder;
use crate::workspace::{is_inside, is_same_path};

/// Somebody is waiting for the file, so a window that does not react is given up soon.
const PATIENCE: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(5);

/// Returns whether a window that shows the same folder has received the request.
pub fn hand_over(parent: &Path, request: &OpenRequest) -> bool {
    let windows = ProgramFolder::in_use_in(parent);
    windows.iter().filter(|window| shows(window, request)).any(|window| send(window, request))
}

fn shows(window: &Path, request: &OpenRequest) -> bool {
    let state = fs::read(window.join(WINDOW_NAME)).ok();
    let state: Option<WindowState> = state.and_then(|state| serde_json::from_slice(&state).ok());
    let Some(shown) = state.and_then(|state| state.folder) else {
        return false;
    };
    match &request.folder {
        Some(folder) => is_same_path(&shown, folder),
        None => request.files.first().is_some_and(|file| is_inside(&file.path, &shown)),
    }
}

fn send(window: &Path, request: &OpenRequest) -> bool {
    let path = request_path(window);
    let written = serde_json::to_vec(request)
        .map_err(Into::into)
        .and_then(|content| atomic_file::replace(&path, &content));
    if written.is_err() {
        return false;
    }
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        if !path.exists() {
            return true;
        }
        thread::sleep(POLL_INTERVAL);
    }
    // If it is gone by now, the window was just in time.
    fs::remove_file(&path).is_err()
}

fn request_path(window: &Path) -> PathBuf {
    let name = format!("{}-{}", std::process::id(), jiff::Timestamp::now().as_nanosecond());
    window.join(name).with_extension(REQUEST_EXTENSION)
}
