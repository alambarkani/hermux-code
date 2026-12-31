use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::extensions::{MANIFEST_NAME, is_link, manifest};
use crate::workspace::file_operations::move_to_trash;

/// Windows keeps folders of running programs in place, and language servers need time to end.
const TIME_TO_BECOME_FREE: Duration = Duration::from_secs(10);
const RETRY_DELAY: Duration = Duration::from_millis(200);
/// Next to the extensions, so that unfinished ones are never loaded.
const UNFINISHED_FOLDER_NAME: &str = "unfinished-extensions";

/// Puts an extension in place of an earlier version, which goes to the Recycle Bin.
pub fn install(extensions_folder: &Path, id: &str, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    let unfinished = extensions_folder.with_file_name(UNFINISHED_FOLDER_NAME).join(id);
    let result = write_files(&unfinished, files)
        .and_then(|()| replace(&extensions_folder.join(id), &unfinished));
    if result.is_err() {
        let _ = fs::remove_dir_all(&unfinished);
    }
    if let Some(parent) = unfinished.parent() {
        // Fails if another window is installing something, which then cleans up.
        let _ = fs::remove_dir(parent);
    }
    result
}

fn write_files(folder: &Path, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        if folder.exists() {
            fs::remove_dir_all(folder)?;
        }
        for (path, content) in files {
            let path: PathBuf = folder.join(path);
            fs::create_dir_all(path.parent().unwrap_or(folder))?;
            fs::write(path, content)?;
        }
        Ok(())
    };
    write().map_err(|error| error.to_string())?;
    // A newer manifest may need a newer editor.
    manifest::load(&folder.join(MANIFEST_NAME))
        .map(drop)
        .map_err(|error| format!("This version of HermuxCode cannot use it: {error}"))
}

fn replace(target: &Path, new: &Path) -> Result<(), String> {
    if is_link(target) {
        return Err("It is already installed as a link to another folder. Uninstall it first, which only removes the link.".to_owned());
    }
    if target.exists() {
        remove(target)?;
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::rename(new, target).map_err(|error| error.to_string())
}

/// Moves an extension to the Recycle Bin. Of a linked one, only the link is removed.
pub fn remove(folder: &Path) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let result = if is_link(folder) {
            fs::remove_dir(folder).map_err(|error| error.to_string())
        } else {
            move_to_trash(folder).map_err(|error| format!("{error:#}"))
        };
        if result.is_ok() || started.elapsed() > TIME_TO_BECOME_FREE {
            return result;
        }
        thread::sleep(RETRY_DELAY);
    }
}
