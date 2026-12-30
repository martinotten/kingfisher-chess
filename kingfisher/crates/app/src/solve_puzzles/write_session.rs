//! Debounced session saves: encode on the state thread, write in a job.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::describe_session::PuzzleSession;
use super::error::SolvePuzzlesError;
use super::port::PuzzleSessionPort;
use super::store_session::encode_session;

/// Default debounce before a started or ended puzzle is stored.
pub const SESSION_DEBOUNCE_MS: u64 = 300;

/// Tracks pending session changes and the one write in flight.
pub struct SessionWriter {
    debounce: Duration,
    revision: u64,
    written_revision: u64,
    due_at: Option<Duration>,
    in_flight: Option<u64>,
    next_number: u64,
    failure_reported: bool,
}

impl SessionWriter {
    /// Creates a writer with the standard debounce.
    pub fn new() -> Self {
        Self::with_debounce(Duration::from_millis(SESSION_DEBOUNCE_MS))
    }

    /// Creates a writer with an explicit debounce.
    pub fn with_debounce(debounce: Duration) -> Self {
        Self {
            debounce,
            revision: 0,
            written_revision: 0,
            due_at: None,
            in_flight: None,
            next_number: 1,
            failure_reported: false,
        }
    }

    /// Marks a session change, optionally starting the save debounce.
    pub fn changed(&mut self, now: Option<Duration>) {
        self.revision = self.revision.saturating_add(1);
        if let Some(now) = now
            && self.due_at.is_none()
        {
            self.due_at = Some(now.saturating_add(self.debounce));
        }
    }

    /// Whether an unwritten change exists.
    pub const fn is_pending(&self) -> bool {
        self.revision != self.written_revision
    }

    /// Time at which the debounced save becomes due, when one is scheduled.
    pub const fn deadline(&self) -> Option<Duration> {
        if self.in_flight.is_some() {
            return None;
        }
        self.due_at
    }

    /// Builds a write request when the debounce is due.
    pub fn take_request(
        &mut self,
        snapshot: SessionSnapshot<'_>,
        now: Duration,
    ) -> Result<Option<SessionWriteRequest>, SolvePuzzlesError> {
        if snapshot.memory_only || self.in_flight.is_some() || !self.is_pending() {
            return Ok(None);
        }
        let Some(due) = self.due_at else {
            return Ok(None);
        };
        if now < due {
            return Ok(None);
        }
        self.schedule_request(snapshot)
    }

    /// Builds an immediate write request for closing the program.
    pub fn take_flush_request(
        &mut self,
        snapshot: SessionSnapshot<'_>,
    ) -> Result<Option<SessionWriteRequest>, SolvePuzzlesError> {
        if snapshot.memory_only || !self.is_pending() {
            return Ok(None);
        }
        self.schedule_request(snapshot)
    }

    fn schedule_request(
        &mut self,
        snapshot: SessionSnapshot<'_>,
    ) -> Result<Option<SessionWriteRequest>, SolvePuzzlesError> {
        let bytes = encode_session(snapshot.session)?;
        self.due_at = None;
        Ok(Some(self.issue(
            snapshot.database.to_path_buf(),
            bytes,
            snapshot.sessions,
        )))
    }

    fn issue(
        &mut self,
        database: PathBuf,
        bytes: Vec<u8>,
        sessions: Arc<dyn PuzzleSessionPort>,
    ) -> SessionWriteRequest {
        let number = self.next_number;
        self.next_number = self.next_number.saturating_add(1);
        self.in_flight = Some(number);
        SessionWriteRequest {
            revision: self.revision,
            number,
            database,
            bytes,
            sessions,
        }
    }

    /// Takes in a finished write; only the first failure of a streak returns
    /// an error. The pending change stays and is retried on the next change.
    pub fn take_result(&mut self, result: SessionWriteResult) -> Result<bool, SolvePuzzlesError> {
        if self.in_flight != Some(result.number) {
            return Ok(false);
        }
        self.in_flight = None;
        match result.outcome {
            Ok(()) => {
                self.written_revision = result.revision;
                self.failure_reported = false;
                Ok(true)
            }
            Err(error) => {
                let report = !self.failure_reported;
                self.failure_reported = true;
                if report { Err(error) } else { Ok(false) }
            }
        }
    }
}

impl Default for SessionWriter {
    fn default() -> Self {
        Self::new()
    }
}

/// Inputs of one session snapshot to store.
pub struct SessionSnapshot<'a> {
    /// Session state to encode.
    pub session: &'a PuzzleSession,
    /// Database key of the session file.
    pub database: &'a Path,
    /// Session file port.
    pub sessions: Arc<dyn PuzzleSessionPort>,
    /// Whether a newer-format file must stay untouched.
    pub memory_only: bool,
}

/// A sendable snapshot of the session waiting to be written.
pub struct SessionWriteRequest {
    revision: u64,
    number: u64,
    database: PathBuf,
    bytes: Vec<u8>,
    sessions: Arc<dyn PuzzleSessionPort>,
}

impl SessionWriteRequest {
    /// Revision of the session captured in this request.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Number of the overwritten bytes; exposed for tests and logs.
    pub const fn bytes_len(&self) -> usize {
        self.bytes.len()
    }

    /// Runs the blocking write through the session port.
    pub fn run(self) -> SessionWriteResult {
        let outcome = self.sessions.write_session(&self.database, &self.bytes);
        SessionWriteResult {
            revision: self.revision,
            number: self.number,
            outcome,
        }
    }
}

/// The result of one session write request.
pub struct SessionWriteResult {
    revision: u64,
    number: u64,
    outcome: Result<(), SolvePuzzlesError>,
}

impl SessionWriteResult {
    /// Revision that was written.
    pub const fn revision(&self) -> u64 {
        self.revision
    }
}
