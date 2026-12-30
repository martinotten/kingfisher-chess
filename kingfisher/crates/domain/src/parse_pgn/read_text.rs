/// Decodes PGN bytes as UTF-8, falling back to Windows-1252 for invalid
/// UTF-8 files.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    bytes.iter().map(|byte| decode_byte(*byte)).collect()
}

/// Decodes one Windows-1252 byte as the fallback character of [`decode_text`].
#[inline]
pub fn decode_byte(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '\u{20ac}', '\u{0081}', '\u{201a}', '\u{0192}', '\u{201e}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02c6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008d}',
        '\u{017d}', '\u{008f}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02dc}', '\u{2122}', '\u{0161}', '\u{203a}',
        '\u{0153}', '\u{009d}', '\u{017e}', '\u{0178}',
    ];
    match byte {
        0x80..=0x9f => HIGH
            .get(usize::from(byte - 0x80))
            .copied()
            .unwrap_or('\u{fffd}'),
        _ => char::from(byte),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_and_windows_1252() {
        assert_eq!(decode_text("Überraschung".as_bytes()), "Überraschung");
        assert_eq!(decode_text(&[0x80, 0x81, 0x82, 0x9f]), "€\u{81}‚Ÿ");
        assert_eq!(decode_text(&[0x41, 0xe4, 0x42]), "AäB");
        assert_eq!(decode_text(&[]), "");
        assert_eq!(decode_text(&[0xe4]), "ä");
    }
}
