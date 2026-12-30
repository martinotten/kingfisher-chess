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
    let file = File::open(path).map_err(|error| open_error(path, error))?;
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
        Some("bz2") => (
            Box::new(bzip2::read::MultiBzDecoder::new(counting)),
            true,
        ),
        _ => (Box::new(counting), false),
    };
    Ok(InputStream {
        reader,
        bytes,
        compressed,
        source: path.to_path_buf(),
    })
}

fn open_error(path: &Path, error: io::Error) -> ImportGamesError {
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
        loop {
            match std::str::from_utf8(&data) {
                Ok(text) => {
                    out.push_str(text);
                    break;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    push_valid(&data, valid, out);
                    match error.error_len() {
                        Some(len) => {
                            let end = valid.saturating_add(len);
                            if let Some(invalid) = data.get(valid..end) {
                                out.push_str(&decode_text(invalid));
                            }
                            let rest = data.get(end..).unwrap_or_default().to_vec();
                            if rest.is_empty() {
                                break;
                            }
                            data = rest;
                        }
                        None => {
                            self.carry = data.get(valid..).unwrap_or_default().to_vec();
                            break;
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn finish(&mut self, out: &mut String) {
        if !self.carry.is_empty() {
            out.push_str(&decode_text(&self.carry));
            self.carry.clear();
        }
    }
}

fn push_valid(data: &[u8], valid: usize, out: &mut String) {
    if let Some(prefix) = data.get(..valid)
        && let Ok(text) = std::str::from_utf8(prefix)
    {
        out.push_str(text);
    }
}
