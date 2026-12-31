//! Encoding and line ending detection for PGN files.

use kingfisher_domain::parse_pgn::decode_text;

/// The text encoding of a PGN file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TextEncoding {
    /// UTF-8, with or without a byte order mark.
    Utf8,
    /// Windows-1252, used for legacy single-byte files.
    Windows1252,
}

/// The line ending used when rewriting a game in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineEnding {
    /// Unix line feed.
    Lf,
    /// Windows carriage return and line feed.
    CrLf,
    /// Classic Mac carriage return.
    Cr,
}

impl LineEnding {
    /// The characters that end a line.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
            Self::Cr => "\r",
        }
    }
}

/// The dominant line ending of `text`, defaulting to LF for one-line text.
pub(super) fn detect_line_ending(text: &str) -> LineEnding {
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' if chars.peek() == Some(&'\n') => {
                crlf += 1;
                chars.next();
            }
            '\r' => cr += 1,
            '\n' => lf += 1,
            _ => {}
        }
    }
    choose_line_ending(crlf, lf, cr)
}

fn choose_line_ending(crlf: usize, lf: usize, cr: usize) -> LineEnding {
    if crlf == 0 && lf == 0 && cr == 0 {
        return LineEnding::Lf;
    }
    if crlf > lf && crlf >= cr {
        LineEnding::CrLf
    } else if lf >= cr {
        LineEnding::Lf
    } else {
        LineEnding::Cr
    }
}

/// Decodes `body` as UTF-8 when valid, otherwise as Windows-1252.
///
/// The byte buffer is consumed so a valid UTF-8 file reuses its allocation
/// instead of being copied.
pub(super) fn decode_body(body: Vec<u8>) -> (TextEncoding, String) {
    match String::from_utf8(body) {
        Ok(text) => (TextEncoding::Utf8, text),
        Err(error) => {
            let bytes = error.into_bytes();
            (TextEncoding::Windows1252, decode_text(&bytes))
        }
    }
}

/// Encodes `text` in `encoding`, returning the first character that cannot
/// be represented.
pub fn encode_text(text: &str, encoding: TextEncoding) -> Result<Vec<u8>, char> {
    match encoding {
        TextEncoding::Utf8 => Ok(text.as_bytes().to_vec()),
        TextEncoding::Windows1252 => encode_windows_1252(text),
    }
}

pub(super) fn encode_windows_1252(text: &str) -> Result<Vec<u8>, char> {
    let mut bytes = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let byte = encode_windows_1252_char(ch).ok_or(ch)?;
        bytes.push(byte);
    }
    Ok(bytes)
}

fn encode_windows_1252_char(ch: char) -> Option<u8> {
    const SPECIAL: [(char, u8); 27] = [
        ('\u{20ac}', 0x80),
        ('\u{201a}', 0x82),
        ('\u{0192}', 0x83),
        ('\u{201e}', 0x84),
        ('\u{2026}', 0x85),
        ('\u{2020}', 0x86),
        ('\u{2021}', 0x87),
        ('\u{02c6}', 0x88),
        ('\u{2030}', 0x89),
        ('\u{0160}', 0x8a),
        ('\u{2039}', 0x8b),
        ('\u{0152}', 0x8c),
        ('\u{017d}', 0x8e),
        ('\u{2018}', 0x91),
        ('\u{2019}', 0x92),
        ('\u{201c}', 0x93),
        ('\u{201d}', 0x94),
        ('\u{2022}', 0x95),
        ('\u{2013}', 0x96),
        ('\u{2014}', 0x97),
        ('\u{02dc}', 0x98),
        ('\u{2122}', 0x99),
        ('\u{0161}', 0x9a),
        ('\u{203a}', 0x9b),
        ('\u{0153}', 0x9c),
        ('\u{017e}', 0x9e),
        ('\u{0178}', 0x9f),
    ];
    if let Some((_, byte)) = SPECIAL.iter().find(|(candidate, _)| *candidate == ch) {
        return Some(*byte);
    }
    let code = u32::from(ch);
    if (code <= 0xff && !(0x80..=0x9f).contains(&code))
        || matches!(code, 0x81 | 0x8d | 0x8f | 0x90 | 0x9d)
    {
        u8::try_from(code).ok()
    } else {
        None
    }
}

/// Converts all line endings in `text` to `ending`.
pub fn normalize_line_endings(text: &str, ending: LineEnding) -> String {
    convert_line_endings(text, ending)
}

pub(super) fn convert_line_endings(text: &str, ending: LineEnding) -> String {
    let target = ending.as_str();
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                output.push_str(target);
            }
            '\n' => output.push_str(target),
            _ => output.push(ch),
        }
    }
    output
}
