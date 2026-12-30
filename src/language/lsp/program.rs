use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Finds the program of a language server. Commands with a slash are inside of the extension,
/// others in the `PATH`. The open folder is never searched, because its files may not be trusted.
pub fn find_program(command: &str, extension_folder: &Path) -> Option<PathBuf> {
    if command.contains(['/', '\\']) {
        return find_in(extension_folder, command);
    }
    let folders = std::env::var_os("PATH")?;
    std::env::split_paths(&folders)
        .filter(|folder| folder.is_absolute())
        .find_map(|folder| find_in(&folder, command))
}

fn find_in(folder: &Path, command: &str) -> Option<PathBuf> {
    executable_names(command)
        .into_iter()
        .map(|name| folder.join(name))
        .find(|path| path.is_file())
}

/// Windows programs are named without their extension. A file that really has none, such as the
/// shell scripts that npm installs next to its `.cmd` files, cannot be started there.
fn executable_names(command: &str) -> Vec<String> {
    const EXTENSIONS: [&str; 4] = ["exe", "com", "cmd", "bat"];
    if !cfg!(windows) {
        return vec![command.to_owned()];
    }
    let extension = Path::new(command).extension().and_then(OsStr::to_str);
    let is_complete = extension.is_some_and(|extension| {
        EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(extension))
    });
    if is_complete {
        return vec![command.to_owned()];
    }
    EXTENSIONS.iter().map(|extension| format!("{command}.{extension}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn programs_are_found_in_the_extension_and_in_the_path() {
        let folder = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) { "server.cmd" } else { "server" };
        fs::create_dir(folder.path().join("bin")).unwrap();
        fs::write(folder.path().join("bin").join(name), "").unwrap();
        fs::write(folder.path().join("bin/server"), "").unwrap();
        let found = find_program("bin/server", folder.path()).unwrap();
        assert_eq!(found.file_name().unwrap(), name);
        assert!(find_program("server", folder.path()).is_none());
        assert!(find_program("cargo", folder.path()).is_some());
    }
}
