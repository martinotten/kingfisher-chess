//! Turning a changed game into exact file bytes while keeping format and
//! untouched games byte-identical.

use std::ops::Range;

use crate::open_game::{FileText, LineEnding, TextEncoding, encode_text, normalize_line_endings};

pub(super) const UTF8_BOM: [u8; 3] = [0xef, 0xbb, 0xbf];

/// Normalizes line endings to LF for a fresh UTF-8 file.
pub(super) fn normalize_lf(pgn: &str) -> String {
    normalize_line_endings(pgn, LineEnding::Lf)
}

pub(super) fn append_encoded(
    output: &mut Vec<u8>,
    text: &str,
    encoding: TextEncoding,
) -> Result<(), char> {
    match encoding {
        TextEncoding::Utf8 => {
            output.extend_from_slice(text.as_bytes());
            Ok(())
        }
        TextEncoding::Windows1252 => {
            let bytes = encode_text(text, encoding)?;
            output.extend_from_slice(&bytes);
            Ok(())
        }
    }
}

fn push_bom(output: &mut Vec<u8>, present: bool) {
    if present {
        output.extend_from_slice(&UTF8_BOM);
    }
}

/// Replaces one range (or the whole empty file) and keeps every other byte.
pub(super) fn edit_bytes(
    file: &FileText,
    range: Option<Range<usize>>,
    replacement: &str,
) -> Result<Vec<u8>, char> {
    let mut output = Vec::new();
    push_bom(&mut output, file.has_bom());
    match range {
        Some(range) => {
            let text = file.text();
            let prefix = text.get(..range.start).unwrap_or("");
            let suffix = text.get(range.end..).unwrap_or("");
            append_encoded(&mut output, prefix, file.encoding())?;
            append_encoded(&mut output, replacement, file.encoding())?;
            append_encoded(&mut output, suffix, file.encoding())?;
        }
        None => append_encoded(&mut output, replacement, file.encoding())?,
    }
    Ok(output)
}

fn append_separator(text: &str, ending: LineEnding) -> String {
    if text.is_empty() {
        return String::new();
    }
    let marker = ending.as_str();
    if text.ends_with('\n') || text.ends_with('\r') {
        marker.to_owned()
    } else {
        format!("{marker}{marker}")
    }
}

/// Appends `replacement` after the existing file text with a blank line.
pub(super) fn append_bytes(file: &FileText, replacement: &str) -> Result<Vec<u8>, char> {
    let separator = append_separator(file.text(), file.line_ending());
    let mut output = Vec::with_capacity(file.stamp().len() as usize + replacement.len());
    push_bom(&mut output, file.has_bom());
    append_encoded(&mut output, file.text(), file.encoding())?;
    append_encoded(&mut output, &separator, file.encoding())?;
    append_encoded(&mut output, replacement, file.encoding())?;
    Ok(output)
}
