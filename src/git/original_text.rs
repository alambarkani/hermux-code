use crate::editor::text_decoding::Decoding;
use crate::editor::text_encoding::TextEncoding;
use crate::editor::text_file;

/// The committed version of a file, as far as it is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OriginalText {
    Loading,
    /// The file is new or its committed version is not text.
    Missing,
    Loaded(String),
}

/// Asks for the committed version of a file in the encoding that its current version has.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct OriginalRequest {
    pub path: String,
    pub encoding: TextEncoding,
    /// For versions from before the file was converted to Unicode.
    pub fallback: TextEncoding,
}

impl OriginalRequest {
    pub fn decode(&self, bytes: &[u8]) -> Option<String> {
        // Detecting a code page would be a guess, while the user can have picked this one.
        let same_code_page = Some(self.encoding).filter(|encoding| encoding.is_code_page()).map(Decoding::Chosen);
        same_code_page
            .into_iter()
            .chain([Decoding::Detected { fallback: self.fallback }])
            .filter_map(|decoding| text_file::decode(bytes, decoding).ok())
            .find(|loaded| !loaded.is_lossy)
            .map(|loaded| loaded.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_versions_are_read_like_the_open_file() {
        let decode = |encoding: &str, bytes: &[u8]| {
            let encoding = TextEncoding::from_name(encoding).unwrap();
            OriginalRequest { path: String::new(), encoding, fallback: TextEncoding::WESTERN }.decode(bytes)
        };
        assert_eq!(decode("KOI8-R", b"\xC1\r\n").as_deref(), Some("\u{430}\n"));
        assert_eq!(decode("KOI8-R", b"\xC3\xA9").as_deref(), Some("\u{446}\u{2558}"), "also if it looks like UTF-8");
        assert_eq!(decode("UTF-8", b"\xE9").as_deref(), Some("\u{e9}"), "the file has been converted");
        assert_eq!(decode("UTF-16 LE", "\u{e9}".as_bytes()).as_deref(), Some("\u{e9}"));
        assert_eq!(decode("UTF-8", b"\xFF\xFEa\0").as_deref(), Some("a"));
        assert_eq!(decode("UTF-8", b"\0\0"), None);
    }
}
