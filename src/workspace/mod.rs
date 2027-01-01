pub mod companion_files;
pub mod file_filter;
pub mod file_index;
pub mod file_operations;
mod file_searcher;
pub mod file_tree;
pub mod hidden_files;
pub mod text_search;
pub mod trust;
pub mod watcher;

use std::path::Path;

/// The path shown to people: relative to the workspace and with forward slashes.
pub fn relative_label(root: Option<&Path>, path: &Path) -> String {
    root.and_then(|root| path.strip_prefix(root).ok())
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Windows ignores case in paths and accepts both slashes.
pub fn is_same_path(first: &Path, second: &Path) -> bool {
    comparable(first) == comparable(second)
}

pub fn is_inside(path: &Path, folder: &Path) -> bool {
    comparable(path).starts_with(&comparable(folder))
}

/// Tells which kind of project a folder belongs to, also if only a part of the project is open.
fn is_in_folder_with(folder: &Path, file: &str) -> bool {
    folder.ancestors().any(|ancestor| ancestor.join(file).is_file())
}

/// Ends with a separator, so that `C:\app` does not cover `C:\app-other`.
fn comparable(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        format!("{}\\", text.replace('/', "\\").to_lowercase().trim_end_matches('\\'))
    } else {
        format!("{}/", text.trim_end_matches('/'))
    }
}
