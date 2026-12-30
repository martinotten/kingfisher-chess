//! Bounded line reading, stderr draining and the tails used in crash reports.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};

use kingfisher_app::run_engine::{EngineLog, EngineLogDirection};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::ChildStderr;
use tokio::task::JoinHandle;

use super::spawn_engine::lock_state;

/// The longest engine line kept in memory.
pub(super) const MAX_LINE_BYTES: usize = 64 * 1024;

const TAIL_LINES: usize = 20;

/// What a reader does with a line longer than its limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LineOverflow {
    /// Refuse the line and report it.
    Refuse,
    /// Keep the prefix and discard the rest of the line.
    Truncate,
}

/// The result of reading one bounded line from engine output.
pub(super) enum LineRead {
    /// One complete line without its line break.
    Line(String),
    /// The line exceeded the allowed length.
    TooLong,
    /// The stream ended before another line arrived.
    Eof,
}

/// A cancel-safe capped line reader that keeps partial lines across drops.
pub(super) struct LineReader<R> {
    inner: BufReader<R>,
    partial: Vec<u8>,
    limit: usize,
    overflow: LineOverflow,
    saw_bytes: bool,
}

impl<R: AsyncRead + Unpin> LineReader<R> {
    /// Wraps a stream with a line limit and an overflow policy.
    pub(super) fn new(reader: R, limit: usize, overflow: LineOverflow) -> Self {
        Self {
            inner: BufReader::new(reader),
            partial: Vec::new(),
            limit,
            overflow,
            saw_bytes: false,
        }
    }

    /// Reads the next line; dropping the future keeps the bytes read so far.
    pub(super) async fn next_line(&mut self) -> io::Result<LineRead> {
        loop {
            let available = self.inner.fill_buf().await?;
            if available.is_empty() {
                return Ok(self.finish_eof());
            }
            self.saw_bytes = true;
            let newline = available.iter().position(|byte| *byte == b'\n');
            let (part_len, consume) = match newline {
                Some(position) => (position, position.saturating_add(1)),
                None => (available.len(), available.len()),
            };
            if self.overflow == LineOverflow::Refuse
                && self.partial.len().saturating_add(part_len) > self.limit
            {
                self.partial.clear();
                self.saw_bytes = false;
                return Ok(LineRead::TooLong);
            }
            let part = available.get(..part_len).unwrap_or(&[]);
            if self.overflow == LineOverflow::Truncate {
                append_bounded(&mut self.partial, part, self.limit);
            } else {
                self.partial.extend_from_slice(part);
            }
            self.inner.consume(consume);
            if newline.is_some() {
                return Ok(self.take_line());
            }
        }
    }

    fn finish_eof(&mut self) -> LineRead {
        if self.saw_bytes || !self.partial.is_empty() {
            self.take_line()
        } else {
            LineRead::Eof
        }
    }

    fn take_line(&mut self) -> LineRead {
        self.saw_bytes = false;
        LineRead::Line(finish_line(std::mem::take(&mut self.partial)))
    }
}

fn append_bounded(buffer: &mut Vec<u8>, bytes: &[u8], max: usize) {
    let room = max.saturating_sub(buffer.len());
    let take = room.min(bytes.len());
    buffer.extend(bytes.iter().take(take).copied());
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
        let mut reader = LineReader::new(stderr, MAX_LINE_BYTES, LineOverflow::Truncate);
        while let Ok(LineRead::Line(line)) = reader.next_line().await {
            log.record(EngineLogDirection::Stderr, line.as_str());
            output.push_stderr(line);
        }
    })
}
