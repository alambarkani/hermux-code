pub mod file_filter;
pub mod file_index;
pub mod file_operations;
mod file_searcher;
pub mod file_tree;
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
    if cfg!(windows) {
        let normalize = |path: &Path| path.to_string_lossy().replace('/', "\\").to_lowercase();
        normalize(first) == normalize(second)
    } else {
        first == second
    }
}
