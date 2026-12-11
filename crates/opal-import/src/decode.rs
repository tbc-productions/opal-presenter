//! Turning file bytes into text: UTF-8 or UTF-16 (with or without a
//! byte-order mark), falling back to Windows-1252, which is what older
//! Windows song files usually are.

/// Decoded text, and the encoding if it had to be guessed.
pub struct Decoded {
    pub text: String,
    /// `Some` when the bytes were not UTF-8 or UTF-16.
    pub guessed: Option<&'static str>,
}

pub fn decode(bytes: &[u8]) -> Decoded {
    let utf = |text| Decoded {
        text,
        guessed: None,
    };
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return utf(String::from_utf8_lossy(rest).into_owned());
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return utf(utf16(rest, u16::from_le_bytes));
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return utf(utf16(rest, u16::from_be_bytes));
    }
    // UTF-16 without a mark: ASCII text has a zero in every other byte.
    if bytes.len() >= 4 {
        let zeros_at = |offset: usize| {
            bytes
                .iter()
                .skip(offset)
                .step_by(2)
                .take(64)
                .filter(|&&b| b == 0)
                .count()
        };
        let pairs = (bytes.len() / 2).min(64);
        if zeros_at(1) * 4 > pairs * 3 && zeros_at(0) == 0 {
            return utf(utf16(bytes, u16::from_le_bytes));
        }
        if zeros_at(0) * 4 > pairs * 3 && zeros_at(1) == 0 {
            return utf(utf16(bytes, u16::from_be_bytes));
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => utf(text.to_owned()),
        // A file cut off part-way through a character (as when detecting
        // from the first few kilobytes) is still UTF-8.
        Err(error) if error.error_len().is_none() => {
            utf(String::from_utf8_lossy(&bytes[..error.valid_up_to()]).into_owned())
        }
        Err(_) => Decoded {
            text: bytes.iter().map(|&b| windows_1252(b)).collect(),
            guessed: Some("Windows-1252"),
        },
    }
}

fn utf16(bytes: &[u8], read: fn([u8; 2]) -> u16) -> String {
    let units = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| read([pair[0], pair[1]]));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

pub(crate) fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž',
        '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

/// Normalises line endings to `\n`.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_with_and_without_bom() {
        assert_eq!(decode("Señor".as_bytes()).text, "Señor");
        assert_eq!(decode(b"\xEF\xBB\xBFhi").text, "hi");
        assert!(decode(b"hi").guessed.is_none());
    }

    #[test]
    fn utf16_both_orders() {
        let le: Vec<u8> = "Grace é"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let be: Vec<u8> = "Grace é"
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect();
        assert_eq!(decode(&[&[0xFF, 0xFE][..], &le].concat()).text, "Grace é");
        assert_eq!(decode(&[&[0xFE, 0xFF][..], &be].concat()).text, "Grace é");
        assert_eq!(decode(&le).text, "Grace é");
        assert_eq!(decode(&be).text, "Grace é");
    }

    #[test]
    fn windows_1252_fallback() {
        let decoded = decode(b"Se\xF1or \x93hi\x94");
        assert_eq!(decoded.text, "Señor “hi”");
        assert_eq!(decoded.guessed, Some("Windows-1252"));
    }

    #[test]
    fn truncated_utf8_is_still_utf8() {
        let bytes = "abé".as_bytes();
        let decoded = decode(&bytes[..bytes.len() - 1]);
        assert_eq!(decoded.text, "ab");
        assert!(decoded.guessed.is_none());
    }
}
