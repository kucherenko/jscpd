//! Reads source files as text, whatever their encoding.

use encoding_rs::{UTF_16BE, UTF_16LE, WINDOWS_1252};
use std::borrow::Cow;
use std::io;
use std::path::Path;

/// The text of a source file, or `None` for a binary file.
///
/// UTF-8 is taken as it is, and UTF-16 is known by its byte-order mark, which
/// stays in the text as that of UTF-8 does. Nothing in a file names an older
/// encoding, so any other file is read as Windows-1252. In a Cyrillic or
/// Japanese file these are the wrong letters, but the lines and the ASCII code
/// stay, and strings that differ stay different, which they would not with
/// U+FFFD for every such byte. In a file that is UTF-8 except for a few bytes,
/// only those are read as Windows-1252.
pub fn decode(bytes: &[u8]) -> Option<Cow<'_, str>> {
    if let Ok(text) = str::from_utf8(bytes) {
        return Some(Cow::Borrowed(text));
    }
    let utf16 = match bytes {
        [0xFF, 0xFE, ..] => Some(UTF_16LE),
        [0xFE, 0xFF, ..] => Some(UTF_16BE),
        _ => None,
    };
    if let Some(encoding) = utf16 {
        return Some(encoding.decode_without_bom_handling(bytes).0);
    }
    if memchr::memchr(0, bytes).is_some() {
        return None;
    }
    let (mut letters, mut stray) = (0, 0);
    for chunk in bytes.utf8_chunks() {
        letters += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        stray += chunk.invalid().len();
    }
    // In an older encoding two letters can look like one of UTF-8 by chance:
    // "В»" in Windows-1251 would be read as "»".
    if stray >= letters && !bytes.starts_with(b"\xEF\xBB\xBF") {
        return Some(WINDOWS_1252.decode_without_bom_handling(bytes).0);
    }
    let mut text = String::with_capacity(bytes.len() + bytes.len() / 8);
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        text.push_str(&WINDOWS_1252.decode_without_bom_handling(chunk.invalid()).0);
    }
    Some(Cow::Owned(text))
}

/// Reads the file at `path` as a scan does ([`decode`]), so that the offsets
/// and lines of a clone fit the text. A binary file is `InvalidData`.
pub fn read(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(std::fs::read(path)?).or_else(|error| {
        decode(error.as_bytes())
            .map(Cow::into_owned)
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str, unit: fn(u16) -> [u8; 2]) -> Vec<u8> {
        text.encode_utf16().flat_map(unit).collect()
    }

    #[test]
    fn utf8_is_borrowed_with_its_mark() {
        let text = "\u{feff}let größe = 1;\n";
        assert!(matches!(decode(text.as_bytes()), Some(Cow::Borrowed(t)) if t == text));
    }

    #[test]
    fn utf16_is_known_by_its_mark() {
        let text = "\u{feff}let größe = '値';\n";
        assert_eq!(decode(&utf16(text, u16::to_le_bytes)).unwrap(), text);
        assert_eq!(decode(&utf16(text, u16::to_be_bytes)).unwrap(), text);
    }

    #[test]
    fn a_byte_that_is_not_utf8_is_windows_1252() {
        assert_eq!(decode(b"gr\xF6\xDFe \x85 \x80\n").unwrap(), "größe … €\n");
        // One old byte does not change the UTF-8 around it.
        assert_eq!(decode(b"\xC3\xA9 \xE9 \xC3\xA9").unwrap(), "é é é");
        assert_eq!(decode(b"\xEF\xBB\xBFgr\xF6\xDFe").unwrap(), "\u{feff}größe");
    }

    #[test]
    fn old_bytes_that_look_like_utf8_are_windows_1252_too() {
        // «АВ» and «А» in Windows-1251: В» is also one letter of UTF-8, »
        assert_eq!(decode(b"'\xAB\xC0\xC2\xBB'").unwrap(), "'«ÀÂ»'");
        assert_eq!(decode(b"'\xAB\xC0\xBB'").unwrap(), "'«À»'");
        assert_ne!(decode(b"'\xC3\xA9\xE9'"), decode(b"'\xE9\xE9'"));
    }

    #[test]
    fn different_bytes_stay_different() {
        let texts: std::collections::HashSet<_> = (0x80..=0xFFu8)
            .map(|byte| decode(&[byte]).unwrap().into_owned())
            .collect();
        assert_eq!(texts.len(), 128);
    }

    #[test]
    fn a_binary_file_has_no_text() {
        assert_eq!(decode(b"\x47\x40\x00\x10\xFF\xB0"), None);
    }
}
