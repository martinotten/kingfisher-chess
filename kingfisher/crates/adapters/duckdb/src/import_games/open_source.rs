//! Opening PGN sources, compressed streams and incremental text decoding.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use kingfisher_app::import_games::ImportGamesError;
use kingfisher_domain::parse_pgn::decode_text;

/// One opened source with its counting reader and decompressor.
pub(crate) struct InputStream {
    pub(crate) reader: Box<dyn Read>,
    pub(crate) bytes: Arc<AtomicU64>,
    pub(crate) compressed: bool,
    pub(crate) source: PathBuf,
}

/// Opens a PGN file, decompressing `.zst`, `.gz` and `.bz2`.
pub(crate) fn open_input(path: &Path) -> Result<InputStream, ImportGamesError> {
    let file = File::open(path).map_err(|error| open_error(path, &error))?;
    let bytes = Arc::new(AtomicU64::new(0));
    let counting = CountingReader {
        inner: file,
        bytes: Arc::clone(&bytes),
    };
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    let (reader, compressed): (Box<dyn Read>, bool) = match extension.as_deref() {
        Some("zst") => (
            Box::new(
                zstd::stream::read::Decoder::new(counting)
                    .map_err(|_| ImportGamesError::DamagedSource(path.to_path_buf()))?,
            ),
            true,
        ),
        Some("gz") => (Box::new(flate2::read::MultiGzDecoder::new(counting)), true),
        Some("bz2") => (Box::new(bzip2::read::MultiBzDecoder::new(counting)), true),
        _ => (Box::new(counting), false),
    };
    Ok(InputStream {
        reader,
        bytes,
        compressed,
        source: path.to_path_buf(),
    })
}

fn open_error(path: &Path, error: &io::Error) -> ImportGamesError {
    match error.kind() {
        io::ErrorKind::NotFound => ImportGamesError::SourceNotFound(path.to_path_buf()),
        _ => ImportGamesError::SourceUnreadable(path.to_path_buf()),
    }
}

struct CountingReader<R> {
    inner: R,
    bytes: Arc<AtomicU64>,
}

impl<R: Read> Read for CountingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buffer)?;
        self.bytes.fetch_add(count as u64, Ordering::Relaxed);
        Ok(count)
    }
}

/// Decodes streamed bytes as UTF-8, falling back to Windows-1252 per
/// incomplete or invalid sequence just like `decode_text`.
#[derive(Default)]
pub(crate) struct TextDecoder {
    carry: Vec<u8>,
}

impl TextDecoder {
    pub(crate) fn push(&mut self, bytes: &[u8], out: &mut String) {
        let mut data = std::mem::take(&mut self.carry);
        data.extend_from_slice(bytes);
        let mut index = 0;
        while index < data.len() {
            let error = match std::str::from_utf8(slice_from(&data, index)) {
                Ok(text) => {
                    out.push_str(text);
                    break;
                }
                Err(error) => error,
            };
            let (next, carry) = decode_error(&data, index, &error, out);
            if let Some(carry) = carry {
                self.carry = carry;
                return;
            }
            index = next;
        }
    }

    pub(crate) fn finish(&mut self, out: &mut String) {
        if !self.carry.is_empty() {
            out.push_str(&decode_text(&self.carry));
            self.carry.clear();
        }
    }
}

fn decode_error(
    data: &[u8],
    index: usize,
    error: &std::str::Utf8Error,
    out: &mut String,
) -> (usize, Option<Vec<u8>>) {
    let valid_end = index.saturating_add(error.valid_up_to());
    push_valid(data, index, valid_end, out);
    let Some(len) = error.error_len() else {
        return (0, Some(data.get(valid_end..).unwrap_or_default().to_vec()));
    };
    let end = valid_end.saturating_add(len);
    if let Some(invalid) = data.get(valid_end..end) {
        push_invalid(invalid, out);
    }
    (end, None)
}

fn slice_from(data: &[u8], index: usize) -> &[u8] {
    data.get(index..).unwrap_or_default()
}

fn push_invalid(invalid: &[u8], out: &mut String) {
    if let [byte] = invalid {
        out.push(decode_single_byte(*byte));
    } else {
        out.push_str(&decode_text(invalid));
    }
}

/// The Windows-1252 mapping used by `decode_text`, without a String allocation.
fn decode_single_byte(byte: u8) -> char {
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

fn push_valid(data: &[u8], start: usize, end: usize, out: &mut String) {
    if let Some(prefix) = data.get(start..end)
        && let Ok(text) = std::str::from_utf8(prefix)
    {
        out.push_str(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn a_too_long_source_path_is_reported_as_unreadable() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("x".repeat(300));
        assert!(matches!(
            open_input(&path),
            Err(ImportGamesError::SourceUnreadable(_))
        ));
    }

    #[test]
    fn text_decoder_decodes_windows_1252_high_bytes_and_multibyte_fallbacks() {
        let mut decoder = TextDecoder::default();
        let mut out = String::new();
        decoder.push(&[0x80, 0x81, 0xE0], &mut out);
        decoder.finish(&mut out);
        assert_eq!(out, "€\u{81}à");
        let mut invalid = String::new();
        push_invalid(&[0xF0, 0x80], &mut invalid);
        assert_eq!(invalid, "ð€");
    }

    #[test]
    fn push_valid_ignores_an_empty_or_non_utf8_range() {
        let mut out = String::new();
        push_valid(b"abc", 0, 3, &mut out);
        assert_eq!(out, "abc");
        push_valid(b"\xff", 0, 1, &mut out);
        assert_eq!(out, "abc");
        assert!(slice_from(b"abc", 9).is_empty());
    }
}
