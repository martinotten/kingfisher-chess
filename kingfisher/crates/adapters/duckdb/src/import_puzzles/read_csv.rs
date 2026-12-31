//! Streaming CSV records from plain and zstd-compressed sources.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use kingfisher_app::import_puzzles::ImportPuzzlesError;
use kingfisher_app::run_jobs::Cancel;

const CHUNK_BYTES: usize = 64 * 1024;

enum ScanStep {
    Continue,
    Record,
    Wait,
}

/// One CSV record without its line terminator.
pub(crate) struct RawCsvRecord {
    pub(crate) line: u64,
    pub(crate) bytes: Vec<u8>,
}

/// A streaming reader of CSV records with bounded memory.
pub(crate) struct CsvStream {
    reader: Box<dyn Read>,
    compressed: bool,
    source: PathBuf,
    source_bytes: u64,
    bytes_read: Arc<AtomicU64>,
    pending: Vec<u8>,
    cursor: usize,
    record_start: usize,
    line: u64,
    in_quotes: bool,
    at_field_start: bool,
    first: bool,
    eof: bool,
}

impl CsvStream {
    /// Opens `source`, decompressing `.zst` files.
    pub(crate) fn open(source: &Path) -> Result<Self, ImportPuzzlesError> {
        let metadata = std::fs::metadata(source).map_err(|error| open_error(source, &error))?;
        if !metadata.is_file() {
            return Err(ImportPuzzlesError::SourceUnreadable(source.to_path_buf()));
        }
        let file = File::open(source).map_err(|error| open_error(source, &error))?;
        let bytes_read = Arc::new(AtomicU64::new(0));
        let counting = CountingReader {
            inner: file,
            bytes: Arc::clone(&bytes_read),
        };
        let compressed = source
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case("zst"));
        let reader: Box<dyn Read> = if compressed {
            Box::new(
                zstd::stream::read::Decoder::new(counting)
                    .map_err(|_| ImportPuzzlesError::DamagedSource(source.to_path_buf()))?,
            )
        } else {
            Box::new(counting)
        };
        Ok(Self {
            reader,
            compressed,
            source: source.to_path_buf(),
            source_bytes: metadata.len(),
            bytes_read,
            pending: Vec::new(),
            cursor: 0,
            record_start: 0,
            line: 1,
            in_quotes: false,
            at_field_start: true,
            first: true,
            eof: false,
        })
    }

    /// Bytes of the whole source as it lies on disk.
    pub(crate) const fn source_bytes(&self) -> u64 {
        self.source_bytes
    }

    /// Raw source bytes read so far.
    pub(crate) fn bytes_read(&self) -> u64 {
        self.bytes_read.load(Ordering::Relaxed)
    }

    /// Reads the next record, or `None` at the end of the source.
    pub(crate) fn next_record(
        &mut self,
        cancel: &Cancel,
    ) -> Result<Option<RawCsvRecord>, ImportPuzzlesError> {
        loop {
            if cancel.is_cancelled() {
                return Err(ImportPuzzlesError::Cancelled);
            }
            if self.first && self.pending.len() < 3 && !self.eof {
                self.read_more()?;
                continue;
            }
            if self.first {
                self.strip_bom();
                self.first = false;
            }
            if let Some(record) = self.scan_record() {
                return Ok(Some(record));
            }
            if self.eof {
                return Ok(self.finish_record());
            }
            self.read_more()?;
        }
    }

    fn strip_bom(&mut self) {
        if self.pending.starts_with(&[0xEF, 0xBB, 0xBF]) {
            self.cursor = 3;
            self.record_start = 3;
        }
    }

    fn scan_record(&mut self) -> Option<RawCsvRecord> {
        loop {
            let Some(&byte) = self.pending.get(self.cursor) else {
                self.compact();
                return None;
            };
            match self.scan_step(byte) {
                ScanStep::Continue => {}
                ScanStep::Record => return self.take_record(self.cursor),
                ScanStep::Wait => return None,
            }
        }
    }

    fn scan_step(&mut self, byte: u8) -> ScanStep {
        if self.in_quotes {
            return self.scan_quoted(byte);
        }
        match byte {
            b'"' if self.at_field_start => {
                self.in_quotes = true;
                self.at_field_start = false;
            }
            b',' => self.at_field_start = true,
            b'\n' => return ScanStep::Record,
            b'\r' => {}
            _ => self.at_field_start = false,
        }
        self.cursor = self.cursor.saturating_add(1);
        ScanStep::Continue
    }

    fn scan_quoted(&mut self, byte: u8) -> ScanStep {
        if byte != b'"' {
            self.cursor = self.cursor.saturating_add(1);
            return ScanStep::Continue;
        }
        match self.pending.get(self.cursor.saturating_add(1)) {
            Some(b'"') => self.cursor = self.cursor.saturating_add(2),
            Some(_) => {
                self.in_quotes = false;
                self.at_field_start = false;
                self.cursor = self.cursor.saturating_add(1);
            }
            None if !self.eof => return ScanStep::Wait,
            None => {
                self.in_quotes = false;
                self.at_field_start = false;
                self.cursor = self.cursor.saturating_add(1);
            }
        }
        ScanStep::Continue
    }

    fn take_record(&mut self, end: usize) -> Option<RawCsvRecord> {
        let line = self.line;
        let mut record_end = end;
        if record_end > self.record_start && self.pending.get(record_end - 1) == Some(&b'\r') {
            record_end -= 1;
        }
        let bytes = self
            .pending
            .get(self.record_start..record_end)
            .map(<[u8]>::to_vec)
            .unwrap_or_default();
        let newlines = bytes.iter().filter(|&&item| item == b'\n').count() as u64;
        self.line = self.line.saturating_add(newlines.saturating_add(1));
        self.record_start = end.saturating_add(1);
        self.cursor = self.record_start;
        self.in_quotes = false;
        self.at_field_start = true;
        Some(RawCsvRecord { line, bytes })
    }

    fn finish_record(&mut self) -> Option<RawCsvRecord> {
        if self.record_start >= self.pending.len() {
            return None;
        }
        let line = self.line;
        let bytes = self
            .pending
            .get(self.record_start..)
            .map(<[u8]>::to_vec)
            .unwrap_or_default();
        self.record_start = self.pending.len();
        self.cursor = self.pending.len();
        Some(RawCsvRecord { line, bytes })
    }

    fn compact(&mut self) {
        if self.record_start > CHUNK_BYTES && self.record_start > self.pending.len() / 2 {
            self.pending.drain(..self.record_start);
            self.cursor = self.cursor.saturating_sub(self.record_start);
            self.record_start = 0;
        }
    }

    fn read_more(&mut self) -> Result<(), ImportPuzzlesError> {
        let mut buffer = [0_u8; CHUNK_BYTES];
        let count = loop {
            match self.reader.read(&mut buffer) {
                Ok(count) => break count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) if self.compressed => {
                    return Err(ImportPuzzlesError::DamagedSource(self.source.clone()));
                }
                Err(_) => {
                    return Err(ImportPuzzlesError::SourceUnreadable(self.source.clone()));
                }
            }
        };
        if count == 0 {
            self.eof = true;
        } else {
            let chunk = buffer.get(..count).unwrap_or_default();
            self.pending.extend_from_slice(chunk);
        }
        Ok(())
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

fn open_error(path: &Path, error: &io::Error) -> ImportPuzzlesError {
    match error.kind() {
        io::ErrorKind::NotFound => ImportPuzzlesError::SourceNotFound(path.to_path_buf()),
        _ => ImportPuzzlesError::SourceUnreadable(path.to_path_buf()),
    }
}

/// Splits one CSV record into fields; returns `None` for malformed quoting.
pub(crate) fn parse_fields(bytes: &[u8]) -> Option<Vec<String>> {
    let mut fields = Vec::new();
    let mut index = 0_usize;
    loop {
        let (field, next) = parse_field(bytes, index)?;
        fields.push(field);
        match bytes.get(next) {
            Some(b',') => index = next.saturating_add(1),
            Some(_) => return None,
            None => return Some(fields),
        }
    }
}

fn parse_field(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    if bytes.get(start) == Some(&b'"') {
        return parse_quoted_field(bytes, start.saturating_add(1));
    }
    let mut content = Vec::new();
    let mut index = start;
    while let Some(&byte) = bytes.get(index) {
        if byte == b',' {
            break;
        }
        if byte == b'"' {
            return None;
        }
        content.push(byte);
        index = index.saturating_add(1);
    }
    Some((String::from_utf8_lossy(&content).into_owned(), index))
}

fn parse_quoted_field(bytes: &[u8], mut index: usize) -> Option<(String, usize)> {
    let mut content = Vec::new();
    loop {
        let &byte = bytes.get(index)?;
        if byte != b'"' {
            content.push(byte);
            index = index.saturating_add(1);
            continue;
        }
        match bytes.get(index.saturating_add(1)) {
            Some(b'"') => {
                content.push(b'"');
                index = index.saturating_add(2);
            }
            Some(b',') | None => {
                return Some((
                    String::from_utf8_lossy(&content).into_owned(),
                    index.saturating_add(1).min(bytes.len()),
                ));
            }
            Some(_) => return None,
        }
    }
}
