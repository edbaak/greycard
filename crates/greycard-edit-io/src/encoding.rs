//! An XMP's bytes as text, whatever encoding they are in: the XMP
//! specification allows UTF-8, UTF-16, and UTF-32, and some programs
//! write an older one-byte encoding. Reading only: what greycard writes
//! is UTF-8.

use std::borrow::Cow;

/// The text of the XMP in `bytes`, without a byte order mark.
///
/// UTF-16 and UTF-32 are told by their mark, or without one by where the
/// zeros of the first `<` are. Bytes that are valid UTF-8 are UTF-8, and
/// others are Windows-1252 (Latin-1 with letters where that has control
/// codes) where the XML declaration says one of the two, or where nothing
/// but ASCII in the file is valid UTF-8, so it cannot be UTF-8 with one
/// letter cut short. Anything else reads with U+FFFD for what is not
/// UTF-8.
pub fn text_of(bytes: &[u8]) -> Cow<'_, str> {
    let wide = match bytes {
        [0xff, 0xfe, 0, 0, ..] | [b'<', 0, 0, 0, ..] => Some(utf_32(bytes, u32::from_le_bytes)),
        [0, 0, 0xfe, 0xff, ..] | [0, 0, 0, b'<', ..] => Some(utf_32(bytes, u32::from_be_bytes)),
        [0xff, 0xfe, ..] | [b'<', 0, ..] => Some(utf_16(bytes, u16::from_le_bytes)),
        [0xfe, 0xff, ..] | [0, b'<', ..] => Some(utf_16(bytes, u16::from_be_bytes)),
        _ => None,
    };
    if let Some(mut text) = wide {
        if text.starts_with('\u{feff}') {
            text.remove(0);
        }
        return Cow::Owned(text);
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Cow::Borrowed(text);
    }
    let one_byte = match declared(bytes).as_deref() {
        Some("iso-8859-1" | "latin1" | "latin-1" | "windows-1252" | "cp1252") => true,
        None | Some("utf-8" | "utf8" | "us-ascii") => {
            bytes.utf8_chunks().all(|c| c.valid().is_ascii())
        }
        Some(_) => false,
    };
    if one_byte {
        Cow::Owned(bytes.iter().map(|b| windows_1252(*b)).collect())
    } else {
        String::from_utf8_lossy(bytes)
    }
}

/// The encoding the XML declaration at the head of `bytes` names, in
/// lowercase; None when it names none, or there is no declaration.
pub(crate) fn declared(bytes: &[u8]) -> Option<String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let rest = bytes.strip_prefix(b"<?xml")?;
    let end = rest.windows(2).position(|w| w == b"?>")?;
    let head = String::from_utf8_lossy(&rest[..end]);
    let said = head.split_once("encoding")?.1.trim_start();
    let said = said.strip_prefix('=')?.trim_start();
    let quote = said.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    Some(said[1..].split(quote).next()?.to_ascii_lowercase())
}

fn utf_16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units = bytes.as_chunks().0.iter().map(|b| unit(*b));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn utf_32(bytes: &[u8], unit: fn([u8; 4]) -> u32) -> String {
    bytes
        .as_chunks()
        .0
        .iter()
        .map(|b| char::from_u32(unit(*b)))
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// One byte of Windows-1252: Latin-1 but for 0x80 to 0x9F, whose five
/// unused codes are U+FFFD.
fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{fffd}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{fffd}', 'Ž',
        '\u{fffd}', '\u{fffd}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{fffd}', 'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9f => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "<x>Malmö, Åre, Łódź 😀</x>";

    fn wide_16(text: &str, bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
        text.encode_utf16().flat_map(bytes).collect()
    }

    fn wide_32(text: &str, bytes: fn(u32) -> [u8; 4]) -> Vec<u8> {
        text.chars().flat_map(|c| bytes(u32::from(c))).collect()
    }

    /// Every encoding XMP allows, in either byte order, with a byte order
    /// mark and without.
    #[test]
    fn the_unicode_encodings_read_with_a_mark_and_without() {
        for mark in ["", "\u{feff}"] {
            let text = format!("{mark}{TEXT}");
            for bytes in [
                text.clone().into_bytes(),
                wide_16(&text, u16::to_le_bytes),
                wide_16(&text, u16::to_be_bytes),
                wide_32(&text, u32::to_le_bytes),
                wide_32(&text, u32::to_be_bytes),
            ] {
                assert_eq!(text_of(&bytes), TEXT, "{:?}", &bytes[..6]);
            }
        }
    }

    /// Latin-1 and Windows-1252 read by their word, by none, and where the
    /// file says UTF-8 and is not.
    #[test]
    fn a_one_byte_encoding_keeps_its_letters() {
        let of = |head: &str| [head.as_bytes(), b"<x>Malm\xf6 \x96 5 \x80</x>"].concat();
        for head in [
            "",
            "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>",
            "<?xml version='1.0' encoding = 'windows-1252'?>",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        ] {
            assert_eq!(text_of(&of(head)), format!("{head}<x>Malmö – 5 €</x>"));
        }
    }

    /// UTF-8 with one letter cut short keeps its others, and an encoding
    /// not known here is not guessed at.
    #[test]
    fn damaged_utf_8_and_an_unknown_encoding_are_not_taken_for_latin_1() {
        let cut = [TEXT.as_bytes(), b"<y>Lule\xc3</y>"].concat();
        assert_eq!(text_of(&cut), format!("{TEXT}<y>Lule\u{fffd}</y>"));
        let head = "<?xml version=\"1.0\" encoding=\"windows-1251\"?>";
        let theirs = [head.as_bytes(), b"<x>\xcc</x>"].concat();
        assert_eq!(text_of(&theirs), format!("{head}<x>\u{fffd}</x>"));
    }

    /// No bytes at all, or half a unit, are read without a panic.
    #[test]
    fn torn_bytes_are_read() {
        assert_eq!(text_of(b""), "");
        assert_eq!(text_of(b"<\0x"), "<");
        assert_eq!(text_of(b"\xff\xfe<\0\x3d\xd8"), "<\u{fffd}");
    }
}
