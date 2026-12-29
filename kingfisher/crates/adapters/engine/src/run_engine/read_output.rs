//! Bounded line reading, stderr draining and the tails used in crash reports.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};

use kingfisher_app::run_engine::{EngineLog, EngineLogDirection};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, BufReader};
use tokio::process::ChildStderr;
use tokio::task::JoinHandle;

use super::spawn_engine::lock_state;

/// The longest engine line kept in memory.
pub(super) const MAX_LINE_BYTES: usize = 8192;

const TAIL_LINES: usize = 20;

/// The result of reading one bounded line from engine output.
pub(super) enum LineRead {
    /// One complete line without its line break.
    Line(String),
    /// The line exceeded the allowed length.
    TooLong,
    /// The stream ended before another line arrived.
    Eof,
}

/// Reads one line, refusing to allocate more than `max` bytes for it.
pub(super) async fn read_line_capped<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    max: usize,
) -> io::Result<LineRead> {
    let mut buffer = Vec::new();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(finish_or_eof(buffer));
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let (part, consume) = match newline {
            Some(position) => (
                available.get(..position).unwrap_or(&[]),
                position.saturating_add(1),
            ),
            None => (available, available.len()),
        };
        if buffer.len().saturating_add(part.len()) > max {
            return Ok(LineRead::TooLong);
        }
        buffer.extend_from_slice(part);
        reader.consume(consume);
        if newline.is_some() {
            return Ok(LineRead::Line(finish_line(buffer)));
        }
    }
}

/// Reads and discards the rest of an oversized stderr line, keeping a prefix.
pub(super) async fn drain_line_capped<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    max: usize,
) -> io::Result<Option<String>> {
    let mut buffer = Vec::new();
    let mut saw_any = false;
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return Ok(saw_any.then(|| finish_line(buffer)));
        }
        saw_any = true;
        let newline = available.iter().position(|byte| *byte == b'\n');
        let (part, consume) = match newline {
            Some(position) => (
                available.get(..position).unwrap_or(&[]),
                position.saturating_add(1),
            ),
            None => (available, available.len()),
        };
        append_bounded(&mut buffer, part, max);
        reader.consume(consume);
        if newline.is_some() {
            return Ok(Some(finish_line(buffer)));
        }
    }
}

fn append_bounded(buffer: &mut Vec<u8>, bytes: &[u8], max: usize) {
    let room = max.saturating_sub(buffer.len());
    let take = room.min(bytes.len());
    buffer.extend(bytes.iter().take(take).copied());
}

fn finish_or_eof(buffer: Vec<u8>) -> LineRead {
    if buffer.is_empty() {
        LineRead::Eof
    } else {
        LineRead::Line(finish_line(buffer))
    }
}

fn finish_line(mut buffer: Vec<u8>) -> String {
    if buffer.last() == Some(&b'\r') {
        buffer.pop();
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

/// The last lines each engine stream wrote, bounded for crash reports.
#[derive(Clone)]
pub(super) struct OutputTail {
    inner: Arc<Mutex<Tail>>,
}

#[derive(Default)]
struct Tail {
    stdout: VecDeque<String>,
    stderr: VecDeque<String>,
}

impl OutputTail {
    /// Creates an empty pair of bounded tails.
    pub(super) fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Tail::default())),
        }
    }

    /// Records the last standard output line.
    pub(super) fn push_stdout(&self, line: String) {
        let mut tail = lock_state(&self.inner);
        push_bounded(&mut tail.stdout, line);
    }

    /// Records the last standard error line.
    pub(super) fn push_stderr(&self, line: String) {
        let mut tail = lock_state(&self.inner);
        push_bounded(&mut tail.stderr, line);
    }

    /// Returns the kept stderr lines followed by the kept stdout lines.
    pub(super) fn snapshot(&self) -> (Vec<String>, Vec<String>) {
        let tail = lock_state(&self.inner);
        (
            tail.stderr.iter().cloned().collect(),
            tail.stdout.iter().cloned().collect(),
        )
    }
}

fn push_bounded(lines: &mut VecDeque<String>, line: String) {
    while lines.len() >= TAIL_LINES {
        lines.pop_front();
    }
    lines.push_back(line);
}

/// Drains stderr until the pipe closes, logging and tailing every line.
pub(super) fn spawn_stderr_task(
    stderr: ChildStderr,
    log: EngineLog,
    output: OutputTail,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut reader = BufReader::new(stderr);
        while let Ok(Some(line)) = drain_line_capped(&mut reader, MAX_LINE_BYTES).await {
            log.record(EngineLogDirection::Stderr, line.as_str());
            output.push_stderr(line);
        }
    })
}
