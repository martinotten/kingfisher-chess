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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StreamState {
    Reading { eof: bool },
    Discarding { skip_to_newline: bool, eof: bool },
    Finished,
}

/// A streaming reader of PGN games with bounded memory.
pub(crate) struct GameStream {
    input: InputStream,
    decoder: TextDecoder,
    pending: String,
    pending_offset: u64,
    scan_at: usize,
    state: StreamState,
}

impl GameStream {
    pub(crate) fn new(path: &Path) -> Result<Self, ImportGamesError> {
        Ok(Self {
            input: open_input(path)?,
            decoder: TextDecoder::default(),
            pending: String::new(),
            pending_offset: 0,
            scan_at: SCAN_MIN,
            state: StreamState::Reading { eof: false },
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
        let mut bytes = 0_usize;
        loop {
            if cancel.is_cancelled() {
                return Err(ImportGamesError::Cancelled);
            }
            if out.len() >= limits.max_games || bytes >= limits.max_bytes {
                return Ok(out);
            }
            if matches!(self.state, StreamState::Discarding { .. }) && self.recover_from_discard() {
                continue;
            }
            if matches!(self.state, StreamState::Discarding { .. }) && self.is_eof() {
                self.pending.clear();
                self.state = StreamState::Finished;
                return Ok(out);
            }
            if !matches!(self.state, StreamState::Discarding { .. })
                && self.pending.len() > MAX_GAME_BYTES
            {
                self.report_oversized(&mut out);
                continue;
            }
            if matches!(self.state, StreamState::Finished) && self.pending.is_empty() {
                return Ok(out);
            }
            if !self.is_eof() && self.pending.len() < self.scan_at {
                self.read_more()?;
                continue;
            }
            self.scan_into(limits, &mut out, &mut bytes)?;
            if out.len() >= limits.max_games || bytes >= limits.max_bytes {
                return Ok(out);
            }
            if self.is_eof() && self.pending.is_empty() {
                self.state = StreamState::Finished;
            }
            if self.is_eof() {
                return Ok(out);
            }
        }
    }

    fn is_eof(&self) -> bool {
        match self.state {
            StreamState::Reading { eof } | StreamState::Discarding { eof, .. } => eof,
            StreamState::Finished => true,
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
            self.state = match self.state {
                StreamState::Reading { .. } => StreamState::Reading { eof: true },
                StreamState::Discarding {
                    skip_to_newline, ..
                } => StreamState::Discarding {
                    skip_to_newline,
                    eof: true,
                },
                StreamState::Finished => StreamState::Finished,
            };
            self.decoder.finish(&mut self.pending);
            return Ok(());
        }
        self.decoder
            .push(buffer.get(..count).unwrap_or_default(), &mut self.pending);
        Ok(())
    }

    fn scan_into(
        &mut self,
        limits: BatchLimits,
        out: &mut Vec<RawGame>,
        bytes: &mut usize,
    ) -> Result<(), ImportGamesError> {
        let ranges = split_games(&self.pending);
        if ranges.is_empty() {
            self.drain_all();
            return Ok(());
        }
        let eof = self.is_eof();
        let available = if eof {
            ranges.len()
        } else {
            ranges.len().saturating_sub(1)
        };
        let mut emitted = 0;
        for range in ranges.iter().take(available) {
            if out.len() >= limits.max_games {
                break;
            }
            let len = range.end.saturating_sub(range.start);
            if !(out.is_empty() && emitted == 0) && bytes.saturating_add(len) > limits.max_bytes {
                break;
            }
            let text = self.pending.get(range.clone()).unwrap_or_default();
            out.push(RawGame {
                text: text.to_owned(),
                offset: self.pending_offset + range.start as u64,
                too_large: false,
            });
            *bytes = bytes.saturating_add(len);
            emitted += 1;
        }
        self.consume_ranges(&ranges, emitted);
        self.scan_at = self.pending.len().saturating_mul(2).max(SCAN_MIN);
        Ok(())
    }

    fn consume_ranges(&mut self, ranges: &[std::ops::Range<usize>], emitted: usize) {
        let keep_index = if matches!(self.state, StreamState::Finished) && emitted == ranges.len() {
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
        let eof = self.is_eof();
        out.push(RawGame {
            text: String::new(),
            offset: self.pending_offset,
            too_large: true,
        });
        if let Some(start) = next_game_start(&self.pending) {
            self.consume_prefix(start);
            self.state = StreamState::Reading { eof };
            self.scan_at = SCAN_MIN;
            return;
        }
        let skip_to_newline = self.drop_until_next_line();
        self.state = StreamState::Discarding {
            skip_to_newline,
            eof,
        };
    }

    fn recover_from_discard(&mut self) -> bool {
        let StreamState::Discarding {
            skip_to_newline,
            eof,
        } = self.state
        else {
            return false;
        };
        if self.pending.is_empty() {
            return false;
        }
        if skip_to_newline && !self.consume_through_newline() {
            return false;
        }
        if let Some(start) = find_tag_line(&self.pending) {
            self.consume_prefix(start);
            self.state = StreamState::Reading { eof };
            self.scan_at = SCAN_MIN;
            return true;
        }
        let skip_to_newline = self.drop_until_next_line();
        self.state = StreamState::Discarding {
            skip_to_newline,
            eof,
        };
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
        true
    }

    fn drop_until_next_line(&mut self) -> bool {
        let text = std::mem::take(&mut self.pending);
        let tail_start = text.rfind('\n').map_or(0, |position| position + 1);
        let tail = text.get(tail_start..).unwrap_or_default();
        if is_tag_prefix(tail) && !tail.is_empty() {
            self.pending = tail.to_owned();
            self.pending_offset = self.pending_offset.saturating_add(tail_start as u64);
            false
        } else {
            self.pending_offset = self.pending_offset.saturating_add(text.len() as u64);
            !text.ends_with('\n')
        }
    }

    fn consume_prefix(&mut self, count: usize) {
        let consumed = count.min(self.pending.len());
        let tail = self.pending.split_off(consumed);
        self.pending = tail;
        self.pending_offset = self.pending_offset.saturating_add(consumed as u64);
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

fn read_error(input: &InputStream) -> ImportGamesError {
    if input.compressed {
        ImportGamesError::DamagedSource(input.source.clone())
    } else {
        ImportGamesError::SourceUnreadable(input.source.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    use super::*;
    use crate::import_games::open_source::TextDecoder;

    fn test_stream(pending: &str, offset: u64) -> GameStream {
        GameStream {
            input: InputStream {
                reader: Box::new(std::io::empty()),
                bytes: Arc::new(AtomicU64::new(0)),
                compressed: false,
                source: PathBuf::from("probe.pgn"),
            },
            decoder: TextDecoder::default(),
            pending: pending.to_owned(),
            pending_offset: offset,
            scan_at: SCAN_MIN,
            state: StreamState::Reading { eof: false },
        }
    }

    #[test]
    fn tag_line_detection_rejects_command_and_missing_names() {
        assert!(is_tag_line("[Event \"E\"]"));
        assert!(is_tag_line("  [White \"A\"]"));
        assert!(is_tag_line("[_custom \"x\"]"));
        assert!(!is_tag_line("["));
        assert!(!is_tag_line("[%cal Ge2e4]"));
        assert!(!is_tag_line("[1 \"x\"]"));
        assert!(!is_tag_line("text [Event \"E\"]"));
    }

    #[test]
    fn tag_prefix_detection_accepts_a_started_name() {
        assert!(is_tag_prefix("["));
        assert!(is_tag_prefix("[E"));
        assert!(is_tag_prefix(" \t[White"));
        assert!(!is_tag_prefix(""));
        assert!(!is_tag_prefix("[%"));
        assert!(!is_tag_prefix("x[Event"));
        assert!(find_tag_line("text\n  [Site \"S\"]").is_some());
        assert_eq!(find_tag_line("no tags\nhere"), None);
    }

    #[test]
    fn next_game_start_skips_the_current_tag_header() {
        let text = "[Event \"A\"]\n[White \"W\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *";
        assert_eq!(next_game_start(text), Some(34));
        let no_header = "1. e4 {\n[Event \"B\"]\n";
        assert_eq!(next_game_start(no_header), Some(8));
        assert_eq!(next_game_start("1. e4 *"), None);
    }

    #[test]
    fn lines_and_whitespace_handle_crlf_and_the_end_of_text() {
        assert_eq!(leading_whitespace("  \n x", 0), 4);
        assert_eq!(line_at("a\r\nb", 0).unwrap().text, "a");
        assert_eq!(line_at("a\r\nb", 0).unwrap().next, 3);
        assert_eq!(line_at("a", 1).unwrap().next, 1);
        assert!(line_at("abc", 4).is_none());
        assert_eq!(skip_header_tags("  [Event \"E\"]\n[Site \"S\"]\ntext"), 25);
        assert_eq!(skip_header_tags("text\n[Event \"E\"]"), 0);
    }

    #[test]
    fn reporting_an_oversized_game_resumes_at_a_tag_line_in_pending() {
        let mut stream = test_stream("huge\n[Event \"Next\"]\n\n1. d4 *", 50);
        let mut out = Vec::new();
        stream.report_oversized(&mut out);
        assert_eq!(out.len(), 1);
        assert!(out[0].too_large);
        assert_eq!(out[0].offset, 50);
        assert_eq!(stream.pending_offset, 55);
        assert!(stream.pending.starts_with("[Event"));
        assert_eq!(stream.state, StreamState::Reading { eof: false });
        assert_eq!(stream.scan_at, SCAN_MIN);
    }

    #[test]
    fn reporting_an_oversized_game_without_a_following_start_discards_input() {
        let mut stream = test_stream("huge text\n", 10);
        let mut out = Vec::new();
        stream.report_oversized(&mut out);
        assert!(out[0].too_large);
        assert!(stream.pending.is_empty());
        assert_eq!(stream.pending_offset, 20);
        assert_eq!(
            stream.state,
            StreamState::Discarding {
                skip_to_newline: false,
                eof: false
            }
        );
    }

    #[test]
    fn recovery_skips_to_the_next_line_before_looking_for_a_tag() {
        let mut stream = test_stream("junk\n[Event \"Next\"]\n", 5);
        stream.state = StreamState::Discarding {
            skip_to_newline: true,
            eof: false,
        };
        assert!(stream.recover_from_discard());
        assert_eq!(stream.pending_offset, 10);
        assert!(stream.pending.starts_with("[Event"));
        assert_eq!(stream.state, StreamState::Reading { eof: false });
    }

    #[test]
    fn recovery_consumes_a_whole_line_when_no_newline_arrives() {
        let mut stream = test_stream("junk", 3);
        stream.state = StreamState::Discarding {
            skip_to_newline: true,
            eof: false,
        };
        assert!(!stream.recover_from_discard());
        assert!(stream.pending.is_empty());
        assert_eq!(stream.pending_offset, 7);
        assert_eq!(
            stream.state,
            StreamState::Discarding {
                skip_to_newline: true,
                eof: false
            }
        );
        assert!(!stream.recover_from_discard());
    }

    #[test]
    fn recovery_finds_a_tag_after_junk_without_skipping_to_newline() {
        let mut stream = test_stream("junk\n[White \"Next\"]\n", 0);
        stream.state = StreamState::Discarding {
            skip_to_newline: false,
            eof: false,
        };
        assert!(stream.recover_from_discard());
        assert_eq!(stream.pending_offset, 5);
        assert!(stream.pending.starts_with("[White"));
        assert_eq!(stream.state, StreamState::Reading { eof: false });
    }

    #[test]
    fn recovery_keeps_a_partial_tag_prefix_for_the_next_chunk() {
        let mut stream = test_stream("junk\n[", 0);
        stream.state = StreamState::Discarding {
            skip_to_newline: false,
            eof: false,
        };
        assert!(!stream.recover_from_discard());
        assert_eq!(stream.pending, "[");
        assert_eq!(stream.pending_offset, 5);
        assert_eq!(
            stream.state,
            StreamState::Discarding {
                skip_to_newline: false,
                eof: false
            }
        );
        stream.pending.push_str("Event \"Next\"]");
        assert!(stream.recover_from_discard());
        assert!(stream.pending.starts_with("[Event"));
        assert_eq!(stream.state, StreamState::Reading { eof: false });
    }

    #[test]
    fn recovery_ends_at_a_tag_line_that_arrives_at_the_end_of_a_chunk() {
        let mut stream = test_stream("junk\n[Ev", 0);
        stream.state = StreamState::Discarding {
            skip_to_newline: false,
            eof: false,
        };
        assert!(stream.recover_from_discard());
        assert_eq!(stream.pending, "[Ev");
        assert_eq!(stream.pending_offset, 5);
        assert_eq!(stream.state, StreamState::Reading { eof: false });
        stream.pending.push_str("ent \"Next\"]");
        assert_eq!(find_tag_line(&stream.pending), Some(0));
    }

    #[test]
    fn recovery_drops_an_unusable_tail_and_marks_mid_line() {
        let mut stream = test_stream("junk\n[%cal", 0);
        stream.state = StreamState::Discarding {
            skip_to_newline: false,
            eof: false,
        };
        assert!(!stream.recover_from_discard());
        assert!(stream.pending.is_empty());
        assert_eq!(stream.pending_offset, 10);
        assert_eq!(
            stream.state,
            StreamState::Discarding {
                skip_to_newline: true,
                eof: false
            }
        );
    }

    #[test]
    fn recovery_with_trailing_newline_starts_a_fresh_line() {
        let mut stream = test_stream("junk\n", 0);
        stream.state = StreamState::Discarding {
            skip_to_newline: false,
            eof: false,
        };
        assert!(!stream.recover_from_discard());
        assert!(stream.pending.is_empty());
        assert_eq!(
            stream.state,
            StreamState::Discarding {
                skip_to_newline: false,
                eof: false
            }
        );
        stream.pending = "more".to_owned();
        stream.state = StreamState::Discarding {
            skip_to_newline: false,
            eof: true,
        };
        assert!(
            stream
                .next_batch(
                    BatchLimits {
                        max_games: 4,
                        max_bytes: 64
                    },
                    &Cancel::new()
                )
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn consume_prefix_clamps_to_the_available_text() {
        let mut stream = test_stream("abc", 1);
        stream.consume_prefix(10);
        assert!(stream.pending.is_empty());
        assert_eq!(stream.pending_offset, 4);
    }

    #[test]
    fn a_cancelled_batch_read_is_rejected() {
        let mut stream = test_stream("", 0);
        let cancel = Cancel::new();
        cancel.cancel();
        assert!(matches!(
            stream.next_batch(
                BatchLimits {
                    max_games: 4,
                    max_bytes: 64,
                },
                &cancel,
            ),
            Err(ImportGamesError::Cancelled)
        ));
    }

    #[test]
    fn recovery_continues_into_scanning_the_recovered_game() {
        let mut stream = test_stream("[Event \"Next\"]\n\n1. e4 *", 0);
        stream.state = StreamState::Discarding {
            skip_to_newline: false,
            eof: false,
        };
        let games = stream
            .next_batch(
                BatchLimits {
                    max_games: 4,
                    max_bytes: 1024,
                },
                &Cancel::new(),
            )
            .unwrap();
        assert_eq!(games.len(), 1);
        assert!(games[0].text.contains("Event"));
    }

    #[test]
    fn batch_reads_continue_after_emitting_and_respect_the_byte_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("games.pgn");
        let first = "[Event \"A\"]\n\n1. e4 *\n\n";
        let second = "[Event \"B\"]\n\n1. d4 *\n\n";
        std::fs::write(&path, format!("{first}{second}")).unwrap();
        let cancel = Cancel::new();
        let limits = BatchLimits {
            max_games: 16,
            max_bytes: first.len(),
        };
        let mut stream = GameStream::new(&path).unwrap();
        let games = stream.next_batch(limits, &cancel).unwrap();
        assert_eq!(games.len(), 1);
        assert!(games[0].text.contains("Event \"A\""));
        let rest = stream.next_batch(limits, &cancel).unwrap();
        assert_eq!(rest.len(), 1);
        assert!(rest[0].text.contains("Event \"B\""));
        assert!(stream.next_batch(limits, &cancel).unwrap().is_empty());
    }

    #[test]
    fn an_already_full_batch_and_finished_stream_paths_are_handled() {
        let mut stream = test_stream("1. e4 *", 0);
        let full = stream
            .next_batch(
                BatchLimits {
                    max_games: 0,
                    max_bytes: 0,
                },
                &Cancel::new(),
            )
            .unwrap();
        assert!(full.is_empty());

        assert!(!stream.recover_from_discard());

        stream.state = StreamState::Discarding {
            skip_to_newline: true,
            eof: false,
        };
        stream.read_more().unwrap();
        assert_eq!(
            stream.state,
            StreamState::Discarding {
                skip_to_newline: true,
                eof: true,
            }
        );
        stream.read_more().unwrap();

        stream.state = StreamState::Finished;
        stream.pending = "abc".into();
        let ranges = [0..1, 1..2];
        stream.consume_ranges(&ranges, ranges.len());
        assert!(stream.pending.is_empty());
        stream.read_more().unwrap();
        assert_eq!(stream.state, StreamState::Finished);
    }
}
