use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

pub fn create_file(parent: &Path, name: &str) -> Result<PathBuf> {
    let path = new_path(parent, name)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::File::create_new(&path).with_context(|| format!("Could not create {name}"))?;
    Ok(path)
}

pub fn create_folder(parent: &Path, name: &str) -> Result<PathBuf> {
    let path = new_path(parent, name)?;
    fs::create_dir_all(&path).with_context(|| format!("Could not create {name}"))?;
    Ok(path)
}

pub fn rename(path: &Path, name: &str) -> Result<PathBuf> {
    let parent = path.parent().context("This item has no parent folder")?;
    let changes_only_case = path
        .file_name()
        .is_some_and(|current| current.to_string_lossy().to_lowercase() == name.to_lowercase());
    let target = if changes_only_case {
        parent.join(name)
    } else {
        new_path(parent, name)?
    };
    fs::rename(path, &target).with_context(|| format!("Could not rename to {name}"))?;
    Ok(target)
}

/// Deletes by moving to the system recycle bin, so it can be restored.
pub fn move_to_trash(path: &Path) -> Result<()> {
    if cfg!(test) {
        // Tests must not fill the real recycle bin.
        let result = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
        return result.context("Could not delete the item");
    }
    trash::delete(path).context("Could not move the item to the Recycle Bin")
}

/// Opens the system file manager with the item selected.
pub fn reveal_in_file_manager(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    std::process::Command::new("open").arg("-R").arg(path).spawn()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    std::process::Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn()?;
    Ok(())
}

fn new_path(parent: &Path, name: &str) -> Result<PathBuf> {
    let name = name.trim();
    let leaves_folder = name
        .split(['/', '\\'])
        .any(|part| part.is_empty() || part == ".." || part == ".");
    if name.is_empty() || leaves_folder {
        bail!("\"{name}\" is not a valid name");
    }
    if let Some(invalid) = name.chars().find(|c| "<>:\"|?*".contains(*c) || c.is_control()) {
        bail!("A name cannot contain {invalid}");
    }
    let path = parent.join(name);
    if path.exists() {
        bail!("{name} already exists");
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_are_created_and_renamed_without_overwriting() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let file = create_file(root, "src/main.rs").unwrap();
        create_file(root, "taken.rs").unwrap();
        assert!(create_file(root, "taken.rs").is_err());
        assert!(create_file(root, "../outside.rs").is_err());
        assert!(create_folder(root, "a:b").is_err());
        assert_eq!(rename(&file, "Main.rs").unwrap(), root.join("src").join("Main.rs"));
        assert!(rename(&root.join("taken.rs"), "src").is_err());
    }
}
