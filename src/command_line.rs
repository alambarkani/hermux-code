//! What the program was asked to open when it was started.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::running_windows::{FileToOpen, OpenRequest};

/// The next argument is a file with a line and a column, such as `main.rs:12:5`.
const GO_TO: &str = "--goto";
/// What programs pass that take this one for VS Code, such as Unity. They expect its window to be used again.
const GO_TO_AS_IN_VS_CODE: &str = "-g";
/// Opens everything in the window that already shows the folder, if there is one.
const REUSE_WINDOW: &str = "--reuse-window";

#[derive(Debug, Default, PartialEq)]
pub struct CommandLine {
    pub request: OpenRequest,
    pub reuses_window: bool,
}

impl CommandLine {
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Self {
        let mut command_line = Self::default();
        let mut arguments = arguments.into_iter();
        while let Some(argument) = arguments.next() {
            if argument == REUSE_WINDOW {
                command_line.reuses_window = true;
            } else if argument == GO_TO || argument == GO_TO_AS_IN_VS_CODE {
                command_line.reuses_window |= argument == GO_TO_AS_IN_VS_CODE;
                let place = arguments.next().map(|place| file_with_place(&place.to_string_lossy()));
                command_line.request.files.extend(place);
            } else {
                command_line.request.add(absolute(Path::new(&argument)));
            }
        }
        command_line
    }
}

/// The line and the column count from one, and can be missing. Paths contain colons as well.
fn file_with_place(text: &str) -> FileToOpen {
    let (path, last) = split_number(text);
    let (path, place) = match (last, split_number(path)) {
        (Some(column), (path, Some(line))) => (path, Some((line, column))),
        (Some(line), _) => (path, Some((line, 1))),
        (None, _) => (text, None),
    };
    let from_zero = |number: usize| number.saturating_sub(1);
    FileToOpen {
        path: absolute(Path::new(path)),
        place: place.map(|(line, column)| (from_zero(line), from_zero(column))),
    }
}

fn split_number(text: &str) -> (&str, Option<usize>) {
    text.rsplit_once(':')
        .and_then(|(rest, number)| Some((rest, Some(number.parse().ok()?))))
        .unwrap_or((text, None))
}

/// The window that opens it can have another working directory.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> CommandLine {
        CommandLine::parse(arguments.iter().map(OsString::from))
    }

    #[test]
    fn places_are_split_from_paths() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a b.cs");
        let name = file.to_str().unwrap();
        let place = |suffix: &str| {
            let parsed = parse(&["--goto", &format!("{name}{suffix}")]).request.files.remove(0);
            assert_eq!(parsed.path, file);
            parsed.place
        };
        assert_eq!(place(""), None);
        assert_eq!(place(":12"), Some((11, 0)));
        assert_eq!(place(":12:5"), Some((11, 4)));
        assert_eq!(place(":0:0"), Some((0, 0)));
    }

    #[test]
    fn programs_can_start_it_like_vs_code() {
        let folder = tempfile::tempdir().unwrap();
        let (root, file) = (folder.path(), folder.path().join("a.cs"));
        let parsed = parse(&[root.to_str().unwrap(), "-g", &format!("{}:1:0", file.display())]);
        assert!(parsed.reuses_window);
        assert_eq!(parsed.request.folder.as_deref(), Some(root));
        assert_eq!(parsed.request.files, [FileToOpen { path: file, place: Some((0, 0)) }]);
    }

    #[test]
    fn folders_files_and_options_are_told_apart() {
        let folder = tempfile::tempdir().unwrap();
        let (root, file) = (folder.path(), folder.path().join("a.cs"));
        let parsed = parse(&["--reuse-window", root.to_str().unwrap(), file.to_str().unwrap()]);
        assert!(parsed.reuses_window);
        assert_eq!(parsed.request.folder.as_deref(), Some(root));
        assert_eq!(parsed.request.files, [FileToOpen { path: file, place: None }]);
        assert_eq!(parse(&[]), CommandLine::default());
        assert_eq!(parse(&["--goto"]), CommandLine::default());
    }
}
