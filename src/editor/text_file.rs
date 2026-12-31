use std::borrow::Cow;
use std::path::Path;
use std::time::SystemTime;
use std::{fs, io};

use serde::{Deserialize, Serialize};

use super::text_decoding::Decoding;
use super::text_encoding::{TextEncoding, UnencodableCharacter};
use crate::atomic_file;

pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFormat {
    pub line_ending: LineEnding,
    /// Missing in backups of version 0.9, which only knew UTF-8.
    #[serde(default)]
    pub encoding: TextEncoding,
    pub has_bom: bool,
}

impl FileFormat {
    /// Only mentions the byte order mark for UTF-8, where it is unusual.
    pub fn encoding_label(&self) -> &'static str {
        match self.encoding {
            TextEncoding::Utf8 if self.has_bom => "UTF-8 with BOM",
            encoding => encoding.name(),
        }
    }
}

impl Default for FileFormat {
    fn default() -> Self {
        Self {
            line_ending: LineEnding::platform_default(),
            encoding: TextEncoding::default(),
            has_bom: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct LoadedText {
    /// The text with every line ending normalized to `\n`.
    pub text: String,
    pub format: FileFormat,
    pub modified: Option<SystemTime>,
    /// Set if the encoding was not detected.
    pub chosen_encoding: Option<TextEncoding>,
    /// The text does not show everything that is in the file, so saving it would lose something.
    pub is_lossy: bool,
}

#[derive(Debug)]
pub enum LoadError {
    Binary,
    /// The file is not valid in the encoding that it seemed to have.
    Invalid(TextEncoding),
    TooLarge,
    Io(io::Error),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Binary => write!(formatter, "it is a binary file"),
            Self::Invalid(encoding) => write!(formatter, "it has bytes that are not valid {}", encoding.name()),
            Self::TooLarge => write!(formatter, "it is larger than 64 MB"),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

#[derive(Debug)]
pub enum SaveError {
    /// Nothing was written.
    Unencodable(UnencodableCharacter),
    Io(io::Error),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unencodable(character) => write!(formatter, "{character}"),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

pub fn load(path: &Path, decoding: Decoding) -> Result<LoadedText, LoadError> {
    let metadata = fs::metadata(path).map_err(LoadError::Io)?;
    if metadata.len() > MAX_FILE_BYTES {
        return Err(LoadError::TooLarge);
    }
    let bytes = fs::read(path).map_err(LoadError::Io)?;
    Ok(LoadedText {
        modified: metadata.modified().ok(),
        ..decode(&bytes, decoding)?
    })
}

pub fn save(path: &Path, text: &str, format: FileFormat) -> Result<Option<SystemTime>, SaveError> {
    let content = encode(text, format).map_err(SaveError::Unencodable)?;
    write(path, &content).map_err(SaveError::Io)
}

pub fn write(path: &Path, content: &[u8]) -> io::Result<Option<SystemTime>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    atomic_file::replace(&target, content)?;
    Ok(fs::metadata(&target)?.modified().ok())
}

pub fn modified_time(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

pub fn decode(bytes: &[u8], decoding: Decoding) -> Result<LoadedText, LoadError> {
    let decoded = decoding.decode(bytes)?;
    let crlf_count = decoded.text.matches("\r\n").count();
    let newline_count = decoded.text.matches('\n').count();
    let line_ending = match newline_count {
        0 => LineEnding::platform_default(),
        _ if crlf_count * 2 >= newline_count => LineEnding::CrLf,
        _ => LineEnding::Lf,
    };
    Ok(LoadedText {
        text: decoded.text.replace("\r\n", "\n"),
        format: FileFormat {
            line_ending,
            encoding: decoded.encoding,
            has_bom: decoded.has_bom,
        },
        modified: None,
        chosen_encoding: match decoding {
            Decoding::Chosen(encoding) => Some(encoding),
            Decoding::Detected { .. } => None,
        },
        is_lossy: decoded.is_lossy,
    })
}

pub fn encode(text: &str, format: FileFormat) -> Result<Vec<u8>, UnencodableCharacter> {
    let body = match format.line_ending {
        LineEnding::Lf => Cow::Borrowed(text),
        LineEnding::CrLf => Cow::Owned(text.replace('\n', "\r\n")),
    };
    let encoded = format.encoding.encode(&body)?;
    if format.has_bom {
        Ok([format.encoding.mark(), encoded.as_ref()].concat())
    } else {
        Ok(encoded.into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DETECTED: Decoding = Decoding::Detected { fallback: TextEncoding::WESTERN };

    #[test]
    fn untouched_files_keep_their_bytes_in_every_encoding() {
        let raw = "one\r\ntwo\rthree\r\n~\\";
        for encoding in TextEncoding::all() {
            let encoded = encoding.encode(raw).unwrap();
            for bytes in [encoded.to_vec(), [encoding.mark(), &encoded].concat()] {
                let loaded = decode(&bytes, Decoding::Chosen(encoding)).unwrap();
                assert_eq!(loaded.text, "one\ntwo\rthree\n~\\");
                assert_eq!(encode(&loaded.text, loaded.format).unwrap(), bytes, "{}", encoding.name());
                let detected = decode(&bytes, DETECTED).unwrap();
                assert_eq!(encode(&detected.text, detected.format).unwrap(), bytes, "{}", encoding.name());
            }
        }
    }

    #[test]
    fn a_text_that_cannot_be_encoded_leaves_the_file_alone() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("note.txt");
        fs::write(&path, b"caf\xE9").unwrap();
        let loaded = load(&path, DETECTED).unwrap();
        let error = save(&path, "caf\u{e9}\n\u{6f22}", loaded.format).unwrap_err();
        assert!(matches!(error, SaveError::Unencodable(UnencodableCharacter { character: '\u{6f22}', line: 1, .. })));
        assert_eq!(fs::read(&path).unwrap(), b"caf\xE9");
        save(&path, "\u{e9}", loaded.format).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"\xE9");
    }

    #[test]
    fn saving_replaces_the_file_and_leaves_no_temporary_behind() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("nested").join("note.txt");
        let format = FileFormat {
            line_ending: LineEnding::Lf,
            ..FileFormat::default()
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
        assert!(matches!(load(&path, DETECTED), Err(LoadError::Binary)));
    }
}
