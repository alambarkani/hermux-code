//! Lets a newly started program hand over what it should open to a window that is already there.
//!
//! Every window has a folder in the configuration, where it says what it shows and others leave
//! their requests. A request that disappears has been received.

mod handover;
mod inbox;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use handover::hand_over;
pub use inbox::WindowInbox;

const WINDOW_NAME: &str = "window.json";
const REQUEST_EXTENSION: &str = "request";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OpenRequest {
    pub folder: Option<PathBuf>,
    pub files: Vec<FileToOpen>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileToOpen {
    pub path: PathBuf,
    /// Line and column, counted from zero.
    pub place: Option<(usize, usize)>,
}

/// What a window tells about itself.
#[derive(Debug, Default, Serialize, Deserialize)]
struct WindowState {
    folder: Option<PathBuf>,
}

impl OpenRequest {
    pub fn is_empty(&self) -> bool {
        self.folder.is_none() && self.files.is_empty()
    }

    pub fn add(&mut self, path: PathBuf) {
        if path.is_dir() {
            self.folder = Some(path);
        } else {
            self.files.push(FileToOpen { path, place: None });
        }
    }
}

fn is_request(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == REQUEST_EXTENSION)
}

#[cfg(test)]
mod tests;
