use std::borrow::Cow;

use super::text_encoding::TextEncoding;
use super::text_file::LoadError;

const PROBE_BYTES: usize = 8192;

/// How to find out the encoding of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decoding {
    /// The fallback is for files that are neither UTF-8 nor UTF-16.
    Detected { fallback: TextEncoding },
    /// Also shows files that are not valid in this encoding.
    Chosen(TextEncoding),
}

/// The characters of a file with its original line endings.
pub struct DecodedText<'a> {
    pub text: Cow<'a, str>,
    pub encoding: TextEncoding,
    pub has_bom: bool,
    /// Encoding the text again would give other bytes.
    pub is_lossy: bool,
}

impl Decoding {
    pub fn decode(self, bytes: &[u8]) -> Result<DecodedText<'_>, LoadError> {
        match self {
            Self::Detected { fallback } => detect(bytes, fallback),
            Self::Chosen(encoding) => Ok(decode_as(encoding, bytes)),
        }
    }
}

fn decode_as(encoding: TextEncoding, bytes: &[u8]) -> DecodedText<'_> {
    let (body, has_bom) = without_mark(encoding, bytes);
    let text = encoding.decode(body);
    DecodedText {
        encoding,
        has_bom,
        is_lossy: text.is_none(),
        text: text.unwrap_or_else(|| Cow::Owned(encoding.decode_with_replacements(body))),
    }
}

fn detect(bytes: &[u8], fallback: TextEncoding) -> Result<DecodedText<'_>, LoadError> {
    if let Some(encoding) = TextEncoding::all().find(|encoding| without_mark(*encoding, bytes).1) {
        return reversible(encoding, bytes).and_then(|decoded| {
            let has_zeros = has_zeros_at_start(decoded.text.as_bytes());
            if has_zeros { Err(LoadError::Binary) } else { Ok(decoded) }
        });
    }
    if has_zeros_at_start(bytes) {
        let encoding = utf16_by_zeros(&bytes[..bytes.len().min(PROBE_BYTES)]).ok_or(LoadError::Binary)?;
        return reversible(encoding, bytes).map_err(|_| LoadError::Binary);
    }
    if let Ok(decoded) = reversible(TextEncoding::Utf8, bytes) {
        return Ok(decoded);
    }
    if bytes.contains(&0) {
        return Err(LoadError::Binary);
    }
    reversible(fallback, bytes)
}

fn reversible(encoding: TextEncoding, bytes: &[u8]) -> Result<DecodedText<'_>, LoadError> {
    let (body, has_bom) = without_mark(encoding, bytes);
    let text = encoding.decode(body).ok_or(LoadError::Invalid(encoding))?;
    Ok(DecodedText { text, encoding, has_bom, is_lossy: false })
}

/// Also tells whether there was one.
fn without_mark(encoding: TextEncoding, bytes: &[u8]) -> (&[u8], bool) {
    match bytes.strip_prefix(encoding.mark()) {
        Some(body) if !encoding.mark().is_empty() => (body, true),
        _ => (bytes, false),
    }
}

fn has_zeros_at_start(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(PROBE_BYTES)].contains(&0)
}

/// Letters, digits and spaces of most Western texts have a zero in their higher byte. The other
/// order of the bytes has them in the lower one, which few characters do.
fn utf16_by_zeros(probe: &[u8]) -> Option<TextEncoding> {
    [TextEncoding::Utf16Le, TextEncoding::Utf16Be].into_iter().find(|encoding| {
        let (mut total, mut western, mut swapped) = (0, 0, 0);
        for unit in encoding.utf16_units(probe) {
            // Small numbers in binary files look like control characters.
            if unit < 0x20 && !matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x1B) {
                return false;
            }
            total += 1;
            western += usize::from(unit < 0x100);
            swapped += usize::from(unit & 0xFF == 0);
        }
        western * 2 >= total && swapped * 20 <= western
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DETECTED: Decoding = Decoding::Detected { fallback: TextEncoding::WESTERN };

    /// The name of the detected encoding, whether there is a mark, and the text.
    fn detected(bytes: &[u8]) -> (&'static str, bool, String) {
        let decoded = DETECTED.decode(bytes).unwrap();
        (decoded.encoding.name(), decoded.has_bom, decoded.text.into_owned())
    }

    #[test]
    fn encodings_are_recognized_in_a_fixed_order() {
        let text = |text: &str| text.to_owned();
        assert_eq!(detected(b""), ("UTF-8", false, text("")));
        assert_eq!(detected("\u{feff}\u{e9}".as_bytes()), ("UTF-8", true, text("\u{e9}")));
        assert_eq!(detected("\u{e9}\u{6f22}".as_bytes()), ("UTF-8", false, text("\u{e9}\u{6f22}")));
        assert_eq!(detected(b"\xFF\xFE\x22\x6F"), ("UTF-16 LE", true, text("\u{6f22}")));
        assert_eq!(detected(b"\xFE\xFF\x6F\x22"), ("UTF-16 BE", true, text("\u{6f22}")));
        assert_eq!(detected(b"a\0\r\0\n\0\xE9\0"), ("UTF-16 LE", false, text("a\r\n\u{e9}")));
        let mostly_western = TextEncoding::Utf16Be.encode("Names such as \u{100}bele are short.").unwrap();
        assert_eq!(detected(&mostly_western).0, "UTF-16 BE");
        assert_eq!(detected(b"caf\xE9 \x80"), ("Windows-1252", false, text("caf\u{e9} \u{20ac}")));
    }

    #[test]
    fn unclear_zeros_mean_binary() {
        let files: [&[u8]; 7] = [
            b"\0\0",
            b"\x01\0\x02",
            b"\x01\0\x02\0",
            b"a\0b",
            b"text\0text",
            b"\xFF\xFE\0\0a\0\0\0",
            b"\xEF\xBB\xBFa\0",
        ];
        for bytes in files {
            assert!(matches!(DETECTED.decode(bytes), Err(LoadError::Binary)), "{bytes:?}");
        }
        let late_zero = [b"\xE9".repeat(PROBE_BYTES).as_slice(), &[0]].concat();
        assert!(matches!(DETECTED.decode(&late_zero), Err(LoadError::Binary)));
    }

    #[test]
    fn only_a_chosen_encoding_shows_invalid_files() {
        let shift_jis = TextEncoding::from_name("Shift_JIS").unwrap();
        let fallback = Decoding::Detected { fallback: shift_jis };
        assert!(matches!(fallback.decode(b"\x82\xA0"), Ok(decoded) if decoded.text == "\u{3042}"));
        assert!(matches!(fallback.decode(b"a\x81"), Err(LoadError::Invalid(encoding)) if encoding == shift_jis));
        for bytes in [&b"\xFF\xFEa"[..], b"\xFF\xFE\0\xD8", b"\xEF\xBB\xBF\xFF"] {
            assert!(matches!(DETECTED.decode(bytes), Err(LoadError::Invalid(_))), "{bytes:?}");
        }
        let chosen = Decoding::Chosen(shift_jis).decode(b"a\x81").unwrap();
        assert_eq!((chosen.text.as_ref(), chosen.is_lossy), ("a\u{fffd}", true));
        let marked = Decoding::Chosen(TextEncoding::Utf16Le).decode(b"\xFF\xFEa\0").unwrap();
        assert_eq!((marked.text.as_ref(), marked.has_bom, marked.is_lossy), ("a", true, false));
    }
}
