//! Streams PGN text into bounded batches of game strings.

use std::io::Read;
use std::path::Path;
use std::sync::atomic::Ordering;

use kingfisher_app::import_games::ImportGamesError;
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::parse_pgn::split_games;

use super::open_source::{InputStream, TextDecoder, open_input};

const CHUNK_BYTES: usize = 64 * 1024;
const SCAN_MIN: usize = 1024 * 1024;
pub(crate) const MAX_GAME_BYTES: usize = 64 * 1024 * 1024;

/// One game's text and its byte offset in the uncompressed stream.
pub(crate) struct RawGame {
    pub(crate) text: String,
    pub(crate) offset: u64,
    pub(crate) too_large: bool,
}

/// Limits for one batch handed to parsing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BatchLimits {
    pub(crate) max_games: usize,
    pub(crate) max_bytes: usize,
}

/// A streaming reader of PGN games with bounded memory.
pub(crate) struct GameStream {
    input: InputStream,
    decoder: TextDecoder,
    pending: String,
    pending_offset: u64,
    scan_at: usize,
    ready: bool,
    eof: bool,
    discarding: bool,
    skip_to_newline: bool,
}

impl GameStream {
    pub(crate) fn new(path: &Path) -> Result<Self, ImportGamesError> {
        Ok(Self {
            input: open_input(path)?,
            decoder: TextDecoder::default(),
            pending: String::new(),
            pending_offset: 0,
            scan_at: SCAN_MIN,
            ready: false,
            eof: false,
            discarding: false,
            skip_to_newline: false,
        })
    }

    pub(crate) fn bytes_read(&self) -> u64 {
        self.input.bytes.load(Ordering::Relaxed)
    }

    /// Reads the next batch of games, or an empty vector at the end.
    pub(crate) fn next_batch(
        &mut self,
        limits: BatchLimits,
        cancel: &Cancel,
    ) -> Result<Vec<RawGame>, ImportGamesError> {
        let mut out = Vec::new();
        loop {
            if cancel.is_cancelled() {
                return Err(ImportGamesError::Cancelled);
            }
            if out.len() >= limits.max_games || batch_bytes(&out) >= limits.max_bytes {
                return Ok(out);
            }
            if self.discarding && self.recover_from_discard() {
                continue;
            }
            if self.discarding && self.eof {
                self.pending.clear();
                return Ok(out);
            }
            if !self.discarding && self.pending.len() > MAX_GAME_BYTES {
                self.report_oversized(&mut out);
                continue;
            }
            if self.pending.is_empty() && self.eof {
                return Ok(out);
            }
            if !self.ready && !self.eof && self.pending.len() < self.scan_at {
                self.read_more()?;
                continue;
            }
            let before = out.len();
            self.scan_into(limits, &mut out)?;
            if self.eof && self.ready {
                continue;
            }
            if out.len() >= limits.max_games || batch_bytes(&out) >= limits.max_bytes {
                return Ok(out);
            }
            if self.eof {
                return Ok(out);
            }
            if out.len() > before {
                continue;
            }
        }
    }

    fn read_more(&mut self) -> Result<(), ImportGamesError> {
        let mut buffer = [0_u8; CHUNK_BYTES];
        let count = loop {
            match self.input.reader.read(&mut buffer) {
                Ok(count) => break count,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return Err(read_error(&self.input)),
            }
        };
        if count == 0 {
            self.eof = true;
            self.decoder.finish(&mut self.pending);
            return Ok(());
        }
        if let Some(chunk) = buffer.get(..count) {
            self.decoder.push(chunk, &mut self.pending);
        }
        Ok(())
    }

    fn scan_into(
        &mut self,
        limits: BatchLimits,
        out: &mut Vec<RawGame>,
    ) -> Result<(), ImportGamesError> {
        let ranges = split_games(&self.pending);
        if ranges.is_empty() {
            self.drain_all();
            self.ready = false;
            return Ok(());
        }
        let available = if self.eof {
            ranges.len()
        } else {
            ranges.len().saturating_sub(1)
        };
        let mut bytes = batch_bytes(out);
        let mut emitted = 0;
        while emitted < available && out.len() < limits.max_games {
            let Some(range) = ranges.get(emitted) else {
                break;
            };
            let len = range.end.saturating_sub(range.start);
            if !(out.is_empty() && emitted == 0) && bytes.saturating_add(len) > limits.max_bytes {
                break;
            }
            let Some(text) = self.pending.get(range.clone()) else {
                return Err(ImportGamesError::DatabaseFailed);
            };
            out.push(RawGame {
                text: text.to_owned(),
                offset: self.pending_offset + range.start as u64,
                too_large: false,
            });
            bytes = bytes.saturating_add(len);
            emitted += 1;
        }
        self.consume_ranges(&ranges, emitted);
        self.ready = self.eof && emitted < ranges.len() || !self.eof && emitted < available;
        if emitted == 0 {
            self.scan_at = self.pending.len().saturating_mul(2).max(SCAN_MIN);
        } else if self.ready {
            self.scan_at = SCAN_MIN;
        } else {
            self.scan_at = self.pending.len().saturating_mul(2).max(SCAN_MIN);
        }
        Ok(())
    }

    fn consume_ranges(&mut self, ranges: &[std::ops::Range<usize>], emitted: usize) {
        let keep_index = if self.eof && emitted == ranges.len() {
            ranges.len()
        } else {
            emitted
        };
        let drain_to = ranges
            .get(keep_index)
            .map_or(self.pending.len(), |range| range.start);
        if drain_to > 0 {
            let tail = self.pending.split_off(drain_to);
            self.pending = tail;
            self.pending_offset = self.pending_offset.saturating_add(drain_to as u64);
        }
    }

    fn report_oversized(&mut self, out: &mut Vec<RawGame>) {
        out.push(RawGame {
            text: String::new(),
            offset: self.pending_offset,
            too_large: true,
        });
        if let Some(start) = next_game_start(&self.pending) {
            self.consume_prefix(start);
            self.discarding = false;
            self.ready = false;
            self.scan_at = SCAN_MIN;
            return;
        }
        self.drop_until_next_line();
        self.discarding = true;
        self.ready = false;
    }

    fn recover_from_discard(&mut self) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        if self.skip_to_newline && !self.consume_through_newline() {
            return false;
        }
        if let Some(start) = find_tag_line(&self.pending) {
            self.consume_prefix(start);
            self.discarding = false;
            self.skip_to_newline = false;
            self.ready = false;
            self.scan_at = SCAN_MIN;
            return true;
        }
        self.drop_until_next_line();
        false
    }

    fn consume_through_newline(&mut self) -> bool {
        let Some(position) = self.pending.find('\n') else {
            let len = self.pending.len();
            self.pending.clear();
            self.pending_offset = self.pending_offset.saturating_add(len as u64);
            return false;
        };
        let drop = position.saturating_add(1);
        self.consume_prefix(drop);
        self.skip_to_newline = false;
        true
    }

    fn drop_until_next_line(&mut self) {
        let text = std::mem::take(&mut self.pending);
        let tail_start = text.rfind('\n').map_or(0, |position| position + 1);
        let tail = text.get(tail_start..).unwrap_or_default();
        if is_tag_prefix(tail) && !tail.is_empty() {
            self.pending = tail.to_owned();
            self.pending_offset = self.pending_offset.saturating_add(tail_start as u64);
            self.skip_to_newline = false;
        } else {
            self.pending_offset = self.pending_offset.saturating_add(text.len() as u64);
            self.skip_to_newline = !text.ends_with('\n');
        }
    }

    fn consume_prefix(&mut self, count: usize) {
        let tail = self.pending.split_off(count.min(self.pending.len()));
        self.pending = tail;
        self.pending_offset = self.pending_offset.saturating_add(count as u64);
    }

    fn drain_all(&mut self) {
        let len = self.pending.len();
        self.pending.clear();
        self.pending_offset = self.pending_offset.saturating_add(len as u64);
    }
}

fn next_game_start(text: &str) -> Option<usize> {
    let after_header = skip_header_tags(text);
    find_tag_line(text.get(after_header..).unwrap_or_default())
        .map(|offset| after_header.saturating_add(offset))
}

fn skip_header_tags(text: &str) -> usize {
    let mut cursor = leading_whitespace(text, 0);
    let mut saw_tag = false;
    while let Some(line) = line_at(text, cursor) {
        if !is_tag_line(line.text) {
            break;
        }
        saw_tag = true;
        cursor = line.next;
    }
    if saw_tag { cursor } else { 0 }
}

fn find_tag_line(text: &str) -> Option<usize> {
    let mut cursor = 0;
    while let Some(line) = line_at(text, cursor) {
        if is_tag_line(line.text) {
            return Some(cursor);
        }
        if line.next == cursor {
            break;
        }
        cursor = line.next;
    }
    None
}

struct TextLine<'a> {
    text: &'a str,
    next: usize,
}

fn line_at(text: &str, start: usize) -> Option<TextLine<'_>> {
    if start > text.len() {
        return None;
    }
    let rest = text.get(start..)?;
    let end = rest.find('\n').map_or(text.len(), |offset| start + offset);
    let next = if end >= text.len() {
        text.len()
    } else {
        end + 1
    };
    let line = text.get(start..end).unwrap_or_default();
    Some(TextLine {
        text: line.trim_end_matches('\r'),
        next,
    })
}

fn leading_whitespace(text: &str, start: usize) -> usize {
    let rest = text.get(start..).unwrap_or_default();
    start.saturating_add(rest.len().saturating_sub(rest.trim_start().len()))
}

fn is_tag_line(line: &str) -> bool {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let bytes = trimmed.as_bytes();
    if bytes.first() != Some(&b'[') {
        return false;
    }
    match bytes.get(1) {
        Some(byte) => byte.is_ascii_alphabetic() || *byte == b'_',
        None => false,
    }
}

fn is_tag_prefix(line: &str) -> bool {
    let trimmed = line.trim_start_matches([' ', '\t']);
    if !trimmed.starts_with('[') {
        return false;
    }
    let bytes = trimmed.as_bytes();
    match bytes.get(1) {
        Some(byte) => byte.is_ascii_alphabetic() || *byte == b'_',
        None => true,
    }
}

fn batch_bytes(games: &[RawGame]) -> usize {
    games.iter().map(|game| game.text.len()).sum()
}

fn read_error(input: &InputStream) -> ImportGamesError {
    if input.compressed {
        ImportGamesError::DamagedSource(input.source.clone())
    } else {
        ImportGamesError::SourceUnreadable(input.source.clone())
    }
}
