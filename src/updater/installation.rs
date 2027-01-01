use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::read::GzDecoder;
use semver::Version;

use crate::workspace::is_same_path;

/// The installer removes files with this extension as well.
const REPLACED_EXTENSION: &str = "old";
const NEW_EXTENSION: &str = "new";

/// A copy of the program that the installer has put in place.
#[derive(Clone, Debug)]
pub struct Installation {
    program: PathBuf,
}

impl Installation {
    /// Other copies are left alone, for example those that Cargo has built.
    pub fn of_this_program() -> Option<Self> {
        let program = std::env::current_exe().ok()?;
        let installed_folder = registry::installed_folder()?;
        is_same_path(program.parent()?, &installed_folder).then_some(Self { program })
    }

    #[cfg(test)]
    pub fn at(program: PathBuf) -> Self {
        Self { program }
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    /// Unpacks the new program and exchanges it with the current one. Windows does not let a
    /// running program be overwritten, but it can be renamed.
    pub fn replace_program(&self, package: &[u8], version: &Version) -> Result<(), String> {
        let new_program = self.program.with_extension(NEW_EXTENSION);
        let result = unpack(package, &new_program).and_then(|()| self.exchange(&new_program));
        if let Err(error) = result {
            let _ = fs::remove_file(&new_program);
            return Err(error.to_string());
        }
        registry::set_installed_version(&self.program, version);
        Ok(())
    }

    fn exchange(&self, new_program: &Path) -> io::Result<()> {
        // Earlier programs can still be running, so each gets a name of its own.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let replaced = self.program.with_extension(format!("{}.{REPLACED_EXTENSION}", now.as_millis()));
        fs::rename(&self.program, &replaced)?;
        fs::rename(new_program, &self.program).inspect_err(|_| {
            let _ = fs::rename(&replaced, &self.program);
        })
    }

    /// Keeps the latest of the replaced programs, in case the new one does not work. Programs that
    /// still run stay until the next time.
    pub fn remove_outdated_programs(&self) {
        let files = self.program.parent().and_then(|folder| fs::read_dir(folder).ok());
        let paths = files.into_iter().flatten().flatten().map(|file| file.path());
        let mut replaced: Vec<PathBuf> =
            paths.filter(|path| path.extension() == Some(OsStr::new(REPLACED_EXTENSION))).collect();
        replaced.sort_by_key(|path| replaced_at(path));
        replaced.pop();
        for path in replaced {
            let _ = fs::remove_file(path);
        }
    }
}

/// Reads the time from names such as `hermux-code.1767225600000.old`.
fn replaced_at(path: &Path) -> Option<u128> {
    Path::new(path.file_stem()?).extension()?.to_str()?.parse().ok()
}

fn unpack(package: &[u8], target: &Path) -> io::Result<()> {
    let mut file = File::create(target)?;
    io::copy(&mut GzDecoder::new(package), &mut file)?;
    file.sync_all()
}

/// The entry in the list of installed apps, which the installer creates.
#[cfg(windows)]
mod registry {
    use std::path::{Path, PathBuf};

    use semver::Version;
    use windows_registry::CURRENT_USER;

    use crate::workspace::is_same_path;

    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\HermuxCode-egui";

    pub fn installed_folder() -> Option<PathBuf> {
        let folder = CURRENT_USER.open(KEY).ok()?.get_string("InstallLocation").ok()?;
        // Collecting the parts drops the slash at the end.
        Some(Path::new(&folder).components().collect())
    }

    /// Only for display, so a failure does not matter.
    pub fn set_installed_version(program: &Path, version: &Version) {
        let is_listed = installed_folder()
            .zip(program.parent())
            .is_some_and(|(installed, folder)| is_same_path(&installed, folder));
        if is_listed && let Ok(key) = CURRENT_USER.options().write().open(KEY) {
            let _ = key.set_string("DisplayVersion", version.to_string());
        }
    }
}

#[cfg(not(windows))]
mod registry {
    use std::path::{Path, PathBuf};

    use semver::Version;

    pub fn installed_folder() -> Option<PathBuf> {
        None
    }

    pub fn set_installed_version(_program: &Path, _version: &Version) {}
}
