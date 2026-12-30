use std::path::Path;
use std::time::SystemTime;
use std::{fs, io};

const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const BINARY_PROBE_BYTES: usize = 8192;
const UTF8_BOM: &str = "\u{feff}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

impl LineEnding {
    pub fn platform_default() -> Self {
        if cfg!(windows) { Self::CrLf } else { Self::Lf }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
        }
    }
}

/// How a file's text was stored on disk, so saving does not rewrite untouched parts of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileFormat {
    pub line_ending: LineEnding,
    pub has_bom: bool,
}

impl Default for FileFormat {
    fn default() -> Self {
        Self {
            line_ending: LineEnding::platform_default(),
            has_bom: false,
        }
    }
}

#[derive(Debug)]
pub struct LoadedText {
    /// The text with every line ending normalized to `\n`.
    pub text: String,
    pub format: FileFormat,
    pub modified: Option<SystemTime>,
}

#[derive(Debug)]
pub enum LoadError {
    Binary,
    NotUtf8,
    TooLarge,
    Io(io::Error),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Binary => write!(formatter, "it is a binary file"),
            Self::NotUtf8 => write!(formatter, "it is not UTF-8 text"),
            Self::TooLarge => write!(formatter, "it is larger than 64 MB"),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

pub fn load(path: &Path) -> Result<LoadedText, LoadError> {
    let metadata = fs::metadata(path).map_err(LoadError::Io)?;
    if metadata.len() > MAX_FILE_BYTES {
        return Err(LoadError::TooLarge);
    }
    let bytes = fs::read(path).map_err(LoadError::Io)?;
    if bytes[..bytes.len().min(BINARY_PROBE_BYTES)].contains(&0) {
        return Err(LoadError::Binary);
    }
    let raw = String::from_utf8(bytes).map_err(|_| LoadError::NotUtf8)?;
    let (text, format) = decode(&raw);
    Ok(LoadedText {
        text,
        format,
        modified: metadata.modified().ok(),
    })
}

/// Writes through a temporary file so a failed save cannot truncate the original.
pub fn save(path: &Path, text: &str, format: FileFormat) -> io::Result<Option<SystemTime>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut temporary_name = target.file_name().unwrap_or_default().to_os_string();
    temporary_name.push(".hermux-tmp");
    let temporary = target.with_file_name(temporary_name);
    fs::write(&temporary, encode(text, format))?;
    if let Ok(metadata) = fs::metadata(&target) {
        fs::set_permissions(&temporary, metadata.permissions())?;
    }
    if let Err(error) = fs::rename(&temporary, &target) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(fs::metadata(&target)?.modified().ok())
}

pub fn modified_time(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

pub fn decode(raw: &str) -> (String, FileFormat) {
    let (body, has_bom) = match raw.strip_prefix(UTF8_BOM) {
        Some(body) => (body, true),
        None => (raw, false),
    };
    let crlf_count = body.matches("\r\n").count();
    let newline_count = body.matches('\n').count();
    let line_ending = match newline_count {
        0 => LineEnding::platform_default(),
        _ if crlf_count * 2 >= newline_count => LineEnding::CrLf,
        _ => LineEnding::Lf,
    };
    let format = FileFormat {
        line_ending,
        has_bom,
    };
    (body.replace("\r\n", "\n"), format)
}

fn encode(text: &str, format: FileFormat) -> String {
    let body = match format.line_ending {
        LineEnding::Lf => text.to_owned(),
        LineEnding::CrLf => text.replace('\n', "\r\n"),
    };
    if format.has_bom {
        format!("{UTF8_BOM}{body}")
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf_and_bom_survive_a_round_trip() {
        let raw = "\u{feff}one\r\ntwo\r\n";
        let (text, format) = decode(raw);
        assert_eq!(text, "one\ntwo\n");
        assert_eq!(encode(&text, format), raw);
    }

    #[test]
    fn saving_replaces_the_file_and_leaves_no_temporary_behind() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("nested").join("note.txt");
        let format = FileFormat {
            line_ending: LineEnding::Lf,
            has_bom: false,
        };
        save(&path, "first", format).unwrap();
        save(&path, "second", format).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "second");
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn binary_files_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("image.bin");
        fs::write(&path, [1, 0, 2]).unwrap();
        assert!(matches!(load(&path), Err(LoadError::Binary)));
    }
}
