use std::borrow::Cow;

use encoding_rs::{
    BIG5_INIT, EUC_JP_INIT, EUC_KR_INIT, Encoding, EncoderResult, GB18030_INIT, GBK_INIT, IBM866_INIT, ISO_8859_2_INIT,
    ISO_8859_15_INIT, KOI8_R_INIT, KOI8_U_INIT, SHIFT_JIS_INIT, WINDOWS_874_INIT, WINDOWS_1250_INIT, WINDOWS_1251_INIT,
    WINDOWS_1252_INIT, WINDOWS_1253_INIT, WINDOWS_1254_INIT, WINDOWS_1255_INIT, WINDOWS_1256_INIT, WINDOWS_1257_INIT,
    WINDOWS_1258_INIT,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// How the characters of a file are stored as bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextEncoding {
    #[default]
    Utf8,
    Utf16Le,
    Utf16Be,
    /// Older encodings, which can only store the characters of some languages.
    CodePage(&'static Encoding),
}

struct CodePage {
    encoding: &'static Encoding,
    name: &'static str,
    region: &'static str,
}

const fn code_page(encoding: &'static Encoding, name: &'static str, region: &'static str) -> CodePage {
    CodePage { encoding, name, region }
}

static CODE_PAGES: [CodePage; 22] = [
    code_page(&WINDOWS_1252_INIT, "Windows-1252", "Western European"),
    code_page(&ISO_8859_15_INIT, "ISO-8859-15", "Western European"),
    code_page(&WINDOWS_1250_INIT, "Windows-1250", "Central European"),
    code_page(&ISO_8859_2_INIT, "ISO-8859-2", "Central European"),
    code_page(&WINDOWS_1251_INIT, "Windows-1251", "Cyrillic"),
    code_page(&KOI8_R_INIT, "KOI8-R", "Cyrillic"),
    code_page(&KOI8_U_INIT, "KOI8-U", "Cyrillic"),
    code_page(&IBM866_INIT, "IBM866", "Cyrillic"),
    code_page(&WINDOWS_1253_INIT, "Windows-1253", "Greek"),
    code_page(&WINDOWS_1254_INIT, "Windows-1254", "Turkish"),
    code_page(&WINDOWS_1255_INIT, "Windows-1255", "Hebrew"),
    code_page(&WINDOWS_1256_INIT, "Windows-1256", "Arabic"),
    code_page(&WINDOWS_1257_INIT, "Windows-1257", "Baltic"),
    code_page(&WINDOWS_1258_INIT, "Windows-1258", "Vietnamese"),
    code_page(&WINDOWS_874_INIT, "Windows-874", "Thai"),
    code_page(&SHIFT_JIS_INIT, "Shift_JIS", "Japanese"),
    code_page(&EUC_JP_INIT, "EUC-JP", "Japanese"),
    code_page(&GBK_INIT, "GBK", "Simplified Chinese"),
    code_page(&GB18030_INIT, "GB18030", "Simplified Chinese"),
    code_page(&BIG5_INIT, "Big5", "Traditional Chinese"),
    code_page(&EUC_KR_INIT, "EUC-KR", "Korean"),
    code_page(&encoding_rs::MACINTOSH_INIT, "Macintosh", "Western European"),
];

/// The first character of a text that an encoding has no bytes for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnencodableCharacter {
    pub character: char,
    /// Counts from zero.
    pub line: usize,
    pub encoding: TextEncoding,
}

impl UnencodableCharacter {
    fn at(offset: usize, text: &str, encoding: TextEncoding) -> Self {
        Self {
            character: text[offset..].chars().next().unwrap_or_default(),
            line: text[..offset].matches('\n').count(),
            encoding,
        }
    }
}

impl std::fmt::Display for UnencodableCharacter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { character, line, encoding } = self;
        let code = u32::from(*character);
        write!(formatter, "line {} has \"{character}\" (U+{code:04X}), which {} cannot store", line + 1, encoding.name())
    }
}

impl TextEncoding {
    pub const WESTERN: Self = Self::CodePage(&WINDOWS_1252_INIT);
    const UNICODE: [Self; 3] = [Self::Utf8, Self::Utf16Le, Self::Utf16Be];

    pub fn all() -> impl Iterator<Item = Self> {
        Self::UNICODE.into_iter().chain(Self::code_pages())
    }

    pub fn code_pages() -> impl Iterator<Item = Self> {
        CODE_PAGES.iter().map(|page| Self::CodePage(page.encoding))
    }

    pub fn is_code_page(self) -> bool {
        matches!(self, Self::CodePage(_))
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::CodePage(encoding) => described(encoding).map_or(encoding.name(), |page| page.name),
        }
    }

    /// For which languages the encoding was made.
    pub fn region(self) -> &'static str {
        match self {
            Self::CodePage(encoding) => described(encoding).map_or("", |page| page.region),
            _ => "Unicode",
        }
    }

    /// Also knows other common names, such as `cp1252` or `latin1`.
    pub fn from_name(name: &str) -> Option<Self> {
        let is_named = |encoding: &Self| encoding.name().eq_ignore_ascii_case(name.trim());
        Self::all().find(is_named).or_else(|| {
            let encoding = Encoding::for_label(name.as_bytes())?;
            described(encoding).map(|page| Self::CodePage(page.encoding))
        })
    }

    /// The byte order mark, which code pages do not have.
    pub fn mark(self) -> &'static [u8] {
        match self {
            Self::Utf8 => &[0xEF, 0xBB, 0xBF],
            Self::Utf16Le => &[0xFF, 0xFE],
            Self::Utf16Be => &[0xFE, 0xFF],
            Self::CodePage(_) => &[],
        }
    }

    /// `None` unless encoding the text again gives the same bytes.
    pub fn decode(self, bytes: &[u8]) -> Option<Cow<'_, str>> {
        match self {
            Self::Utf8 => std::str::from_utf8(bytes).ok().map(Cow::Borrowed),
            Self::Utf16Le | Self::Utf16Be => {
                let units = self.utf16_units(bytes);
                let text = char::decode_utf16(units).collect::<Result<String, _>>().ok()?;
                bytes.len().is_multiple_of(2).then_some(Cow::Owned(text))
            }
            Self::CodePage(encoding) => {
                let text = encoding.decode_without_bom_handling_and_without_replacement(bytes)?;
                // Some have several byte sequences for one character, of which only one is written.
                let is_reversible = encode_in_code_page(encoding, &text).is_ok_and(|encoded| encoded == bytes);
                is_reversible.then_some(text)
            }
        }
    }

    /// Shows what is invalid as `U+FFFD`.
    pub fn decode_with_replacements(self, bytes: &[u8]) -> String {
        match self {
            Self::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
            Self::Utf16Le | Self::Utf16Be => {
                let units = char::decode_utf16(self.utf16_units(bytes));
                let cut_off = (!bytes.len().is_multiple_of(2)).then_some(char::REPLACEMENT_CHARACTER);
                units.map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER)).chain(cut_off).collect()
            }
            Self::CodePage(encoding) => encoding.decode_without_bom_handling(bytes).0.into_owned(),
        }
    }

    /// Never replaces a character by a similar one or a question mark.
    pub fn encode(self, text: &str) -> Result<Cow<'_, [u8]>, UnencodableCharacter> {
        match self {
            Self::Utf8 => Ok(Cow::Borrowed(text.as_bytes())),
            Self::Utf16Le => Ok(text.encode_utf16().flat_map(u16::to_le_bytes).collect()),
            Self::Utf16Be => Ok(text.encode_utf16().flat_map(u16::to_be_bytes).collect()),
            Self::CodePage(encoding) => encode_in_code_page(encoding, text)
                .map(Cow::Owned)
                .map_err(|offset| UnencodableCharacter::at(offset, text, self)),
        }
    }

    /// Without an odd byte at the end.
    pub fn utf16_units(self, bytes: &[u8]) -> impl Iterator<Item = u16> {
        let read = if self == Self::Utf16Be { u16::from_be_bytes } else { u16::from_le_bytes };
        bytes.as_chunks::<2>().0.iter().map(move |unit| read(*unit))
    }
}

fn described(encoding: &'static Encoding) -> Option<&'static CodePage> {
    CODE_PAGES.iter().find(|page| page.encoding == encoding)
}

/// Fails with the offset of the first character that would not come back when reading the bytes.
fn encode_in_code_page(encoding: &'static Encoding, text: &str) -> Result<Vec<u8>, usize> {
    let mut encoder = encoding.new_encoder();
    let mut bytes = Vec::with_capacity(text.len() + 16);
    let mut read = 0;
    loop {
        let (result, newly_read) = encoder.encode_from_utf8_to_vec_without_replacement(&text[read..], &mut bytes, true);
        read += newly_read;
        match result {
            EncoderResult::InputEmpty => break,
            EncoderResult::OutputFull => bytes.reserve(text.len() - read + 16),
            EncoderResult::Unmappable(character) => return Err(read - character.len_utf8()),
        }
    }
    // Some encoders write similar characters, such as a backslash for a yen sign in Shift_JIS.
    let decoded = encoding.decode_without_bom_handling(&bytes).0;
    let difference = text.char_indices().zip(decoded.chars()).find(|((_, original), stored)| original != stored);
    match difference {
        Some(((offset, _), _)) => Err(offset),
        None if decoded.len() != text.len() => Err(decoded.len().min(text.len())),
        None => Ok(bytes),
    }
}

impl Serialize for TextEncoding {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for TextEncoding {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_name(&name).ok_or_else(|| serde::de::Error::custom(format!("unknown encoding {name}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> TextEncoding {
        TextEncoding::from_name(name).unwrap()
    }

    #[test]
    fn every_encoding_is_found_by_its_name_and_by_common_other_names() {
        for encoding in TextEncoding::all() {
            assert_eq!(TextEncoding::from_name(encoding.name()), Some(encoding));
            assert!(!encoding.region().is_empty());
        }
        assert_eq!(named("cp1252"), TextEncoding::WESTERN);
        assert_eq!(named("latin1"), TextEncoding::WESTERN);
        assert_eq!(TextEncoding::from_name("EBCDIC"), None);
    }

    #[test]
    fn whatever_decodes_encodes_to_the_same_bytes_in_every_encoding() {
        let mut texts_per_encoding = Vec::new();
        for encoding in TextEncoding::all() {
            let mut decoded_count = 0;
            for first in 0..=255u8 {
                for second in 0..=255u8 {
                    for bytes in [&[first, second][..], &[first, second, 0x41, 0x42], &[0x81, 0x30, first, second]] {
                        if let Some(text) = encoding.decode(bytes) {
                            assert_eq!(encoding.encode(&text).as_deref(), Ok(bytes), "{}", encoding.name());
                            decoded_count += 1;
                        }
                    }
                }
            }
            texts_per_encoding.push(decoded_count);
        }
        assert!(texts_per_encoding.iter().all(|count| *count > 10_000), "{texts_per_encoding:?}");
    }

    #[test]
    fn whatever_encodes_decodes_to_the_same_character_in_every_encoding() {
        for encoding in TextEncoding::all() {
            for character in '\0'..='\u{2ffff}' {
                let mut buffer = [0; 4];
                let text: &str = character.encode_utf8(&mut buffer);
                match encoding.encode(text) {
                    Ok(bytes) => assert_eq!(encoding.decode_with_replacements(&bytes), text, "{}", encoding.name()),
                    Err(error) => assert_eq!((error.character, error.line), (character, 0)),
                }
            }
        }
    }

    #[test]
    fn characters_without_bytes_are_named_with_their_line() {
        let error = TextEncoding::WESTERN.encode("caf\u{e9}\r\n\u{20ac}\r\n\u{6f22} \u{1f600}").unwrap_err();
        assert_eq!(error, UnencodableCharacter { character: '\u{6f22}', line: 2, encoding: TextEncoding::WESTERN });
        assert_eq!(error.to_string(), "line 3 has \"\u{6f22}\" (U+6F22), which Windows-1252 cannot store");
        let similar = named("Shift_JIS").encode("a\n\u{a5}").unwrap_err();
        assert_eq!((similar.character, similar.line), ('\u{a5}', 1), "a backslash would be stored instead");
    }

    #[test]
    fn invalid_bytes_are_refused_or_replaced() {
        let broken: [(TextEncoding, &[u8]); 5] = [
            (TextEncoding::Utf8, b"a\xFF"),
            (TextEncoding::Utf16Le, b"a\0b"),
            (TextEncoding::Utf16Be, b"\0a\xD8\x00"),
            (named("Shift_JIS"), b"a\x81"),
            (named("Windows-1253"), b"a\xAA"),
        ];
        for (encoding, bytes) in broken {
            assert_eq!(encoding.decode(bytes), None);
            assert_eq!(encoding.decode_with_replacements(bytes), "a\u{fffd}");
        }
    }
}
