//! A bounded log of the lines exchanged with an engine.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

/// Which direction a logged line travelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineLogDirection {
    /// A command sent to the engine.
    Sent,
    /// A line received from the engine's standard output.
    Received,
    /// A line received from the engine's standard error.
    Stderr,
}

/// One line in an engine log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineLogEntry {
    /// The direction the line travelled.
    pub direction: EngineLogDirection,
    /// The line without its trailing line break.
    pub text: String,
}

#[derive(Debug)]
struct LogState {
    capacity: usize,
    entries: VecDeque<EngineLogEntry>,
}

/// A clonable handle to a bounded log of the last lines of an engine session.
#[derive(Clone, Debug)]
pub struct EngineLog {
    inner: Arc<Mutex<LogState>>,
}

impl EngineLog {
    /// Creates a log that keeps at most `capacity` entries.
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(LogState {
                capacity,
                entries: VecDeque::with_capacity(capacity),
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, LogState> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Appends one line, dropping the oldest entry when the log is full.
    pub fn record(&self, direction: EngineLogDirection, text: impl Into<String>) {
        let mut state = self.lock();
        if state.capacity == 0 {
            return;
        }
        if state.entries.len() >= state.capacity {
            state.entries.pop_front();
        }
        state.entries.push_back(EngineLogEntry {
            direction,
            text: text.into(),
        });
    }

    /// Returns the kept entries from oldest to newest.
    pub fn entries(&self) -> Vec<EngineLogEntry> {
        let state = self.lock();
        state.entries.iter().cloned().collect()
    }
}

/// Writes entries as text: `>` marks what was sent, `<` what the engine
/// answered and `!` what it wrote to its error output.
pub fn write_engine_log(entries: &[EngineLogEntry]) -> String {
    let mark = |entry: &EngineLogEntry| match entry.direction {
        EngineLogDirection::Sent => '>',
        EngineLogDirection::Received => '<',
        EngineLogDirection::Stderr => '!',
    };
    let lines = entries
        .iter()
        .map(|entry| format!("{} {}\n", mark(entry), entry.text));
    lines.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_shows_who_wrote_each_line() {
        let log = EngineLog::new(4);
        log.record(EngineLogDirection::Sent, "uci");
        log.record(EngineLogDirection::Received, "uciok");
        log.record(EngineLogDirection::Stderr, "no network file");
        let text = write_engine_log(&log.entries());
        assert_eq!(text, "> uci\n< uciok\n! no network file\n");
        assert_eq!(write_engine_log(&[]), "");
    }

    #[test]
    fn a_poisoned_log_lock_still_records_and_reads() {
        let log = EngineLog::new(2);
        let poisoned = log.clone();
        drop(
            std::thread::spawn(move || {
                let _guard = poisoned.inner.lock().unwrap();
                panic!("poison the log lock");
            })
            .join(),
        );
        log.record(EngineLogDirection::Sent, "uci");
        assert_eq!(log.entries().len(), 1);
    }
}
