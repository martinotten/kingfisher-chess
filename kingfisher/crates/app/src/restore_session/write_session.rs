//! Debounced session writes with snapshots, backoff and out-of-order safety.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::arrange_tabs::{TabId, Tabs};

use super::error::RestoreSessionError;
use super::port::SessionFilePort;
use super::write_tabs::snapshot_bytes;

/// Default debounce for session writes.
pub const SESSION_DEBOUNCE_MS: u64 = 300;

const MAX_BACKOFF: Duration = Duration::from_secs(60);

/// Owns the debounce, retry backoff and pending work of session persistence.
pub struct WriteSession {
    debounce: Duration,
    revision: u64,
    written_revision: u64,
    due_at: Option<Duration>,
    retry_at: Option<Duration>,
    backoff: Duration,
    failure_reported: bool,
    in_flight: Option<u64>,
    next_number: u64,
    gate: Arc<Mutex<Option<u64>>>,
}

impl WriteSession {
    /// Creates a writer with the standard debounce interval.
    pub fn new() -> Self {
        Self::with_debounce(Duration::from_millis(SESSION_DEBOUNCE_MS))
    }

    /// Creates a writer with an explicit debounce interval.
    pub fn with_debounce(debounce: Duration) -> Self {
        Self {
            debounce,
            revision: 0,
            written_revision: 0,
            due_at: None,
            retry_at: None,
            backoff: debounce,
            failure_reported: false,
            in_flight: None,
            next_number: 1,
            gate: Arc::new(Mutex::new(None)),
        }
    }

    /// Marks the session changed at `now`. The first change fixes the deadline.
    pub fn schedule_save(&mut self, now: Duration) {
        self.revision = self.revision.saturating_add(1);
        if self.due_at.is_none() {
            self.due_at = Some(now.saturating_add(self.debounce));
        }
    }

    /// Whether a write is still pending, including a change made during one.
    pub const fn is_pending(&self) -> bool {
        self.revision != self.written_revision
    }

    /// The next write deadline, or `None` when nothing is waiting or a write is in flight.
    pub fn deadline(&self) -> Option<Duration> {
        if self.in_flight.is_some() || !self.is_pending() {
            return None;
        }
        Some(self.retry_at.or(self.due_at).unwrap_or(Duration::ZERO))
    }

    /// Releases a write whose job vanished without returning a result.
    pub fn abandon_in_flight(&mut self) {
        self.in_flight = None;
    }

    fn is_due(&self, now: Duration) -> bool {
        if self.in_flight.is_some() || !self.is_pending() {
            return false;
        }
        match (self.retry_at, self.due_at) {
            (Some(retry_at), _) => now >= retry_at,
            (None, Some(due_at)) => now >= due_at,
            (None, None) => true,
        }
    }

    /// Takes a sendable snapshot request when a write is due, without I/O.
    ///
    /// # Errors
    ///
    /// Returns an encoding error when the session cannot be serialized.
    pub fn take_write_request(
        &mut self,
        tabs: &Tabs,
        now: Duration,
    ) -> Result<Option<SessionWriteRequest>, RestoreSessionError> {
        self.take_write_request_with(tabs, now, &HashMap::new())
    }

    /// Takes a write request with the PGNs of unfinished activity tabs.
    ///
    /// # Errors
    ///
    /// Returns an encoding error when the session cannot be serialized.
    pub fn take_write_request_with(
        &mut self,
        tabs: &Tabs,
        now: Duration,
        activity_games: &HashMap<TabId, String>,
    ) -> Result<Option<SessionWriteRequest>, RestoreSessionError> {
        if !self.is_due(now) {
            return Ok(None);
        }
        let bytes = snapshot_bytes(tabs, activity_games)?;
        self.due_at = None;
        Ok(Some(self.issue_request(bytes)))
    }

    fn issue_request(&mut self, bytes: Vec<u8>) -> SessionWriteRequest {
        let number = self.next_number;
        self.next_number = self.next_number.saturating_add(1);
        self.in_flight = Some(number);
        SessionWriteRequest {
            revision: self.revision,
            number,
            bytes,
            gate: Arc::clone(&self.gate),
        }
    }

    /// Takes a snapshot request for an immediate write, without I/O.
    ///
    /// # Errors
    ///
    /// Returns an encoding error when the session cannot be serialized.
    pub fn take_flush_request(
        &mut self,
        tabs: &Tabs,
    ) -> Result<SessionWriteRequest, RestoreSessionError> {
        self.take_flush_request_with(tabs, &HashMap::new())
    }

    /// Takes a flush request with the PGNs of unfinished activity tabs.
    ///
    /// # Errors
    ///
    /// Returns an encoding error when the session cannot be serialized.
    pub fn take_flush_request_with(
        &mut self,
        tabs: &Tabs,
        activity_games: &HashMap<TabId, String>,
    ) -> Result<SessionWriteRequest, RestoreSessionError> {
        let bytes = snapshot_bytes(tabs, activity_games)?;
        self.due_at = None;
        Ok(self.issue_request(bytes))
    }

    /// Takes in a finished request on the UI thread. Changes made while the
    /// write ran keep the writer pending for the next revision.
    ///
    /// # Errors
    ///
    /// Returns the port error on the first failure of a streak.
    pub fn take_write_result(
        &mut self,
        result: SessionWriteResult,
        now: Duration,
    ) -> Result<bool, RestoreSessionError> {
        if self.in_flight != Some(result.number) || !Arc::ptr_eq(&self.gate, &result.gate) {
            return Ok(false);
        }
        self.in_flight = None;
        match result.outcome {
            Ok(()) => {
                self.mark_written(result.revision);
                Ok(true)
            }
            Err(error) => self.record_failure(error, now),
        }
    }

    fn mark_written(&mut self, revision: u64) {
        self.written_revision = revision;
        self.retry_at = None;
        self.backoff = self.debounce;
        self.failure_reported = false;
    }

    fn record_failure(
        &mut self,
        error: RestoreSessionError,
        now: Duration,
    ) -> Result<bool, RestoreSessionError> {
        let report = !self.failure_reported;
        self.failure_reported = true;
        self.retry_at = Some(now.saturating_add(self.backoff));
        self.backoff = self.backoff.saturating_mul(2).min(MAX_BACKOFF);
        if report { Err(error) } else { Ok(false) }
    }

    /// Writes the current tabs immediately and blocks the calling thread.
    /// Use only for the final flush when quitting.
    ///
    /// # Errors
    ///
    /// Returns a port or encoding error when the write fails.
    pub fn flush(
        &mut self,
        port: &dyn SessionFilePort,
        tabs: &Tabs,
    ) -> Result<(), RestoreSessionError> {
        self.flush_with(port, tabs, &HashMap::new())
    }

    /// Flushes the session with the PGNs of unfinished activity tabs.
    ///
    /// # Errors
    ///
    /// Returns a port or encoding error when the write fails.
    pub fn flush_with(
        &mut self,
        port: &dyn SessionFilePort,
        tabs: &Tabs,
        activity_games: &HashMap<TabId, String>,
    ) -> Result<(), RestoreSessionError> {
        let request = self.take_flush_request_with(tabs, activity_games)?;
        let result = request.run(port);
        self.in_flight = None;
        match result.outcome {
            Ok(()) => {
                self.mark_written(result.revision);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
}

impl Default for WriteSession {
    fn default() -> Self {
        Self::new()
    }
}

/// A sendable snapshot of the tabs waiting to be written on any thread.
pub struct SessionWriteRequest {
    revision: u64,
    number: u64,
    bytes: Vec<u8>,
    gate: Arc<Mutex<Option<u64>>>,
}

impl SessionWriteRequest {
    /// Revision of the tabs captured in this request.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Writes the captured bytes through `port`; run this on any thread.
    /// Older revisions wait for the shared writer lock and are skipped if a
    /// newer revision was already written.
    pub fn run(self, port: &dyn SessionFilePort) -> SessionWriteResult {
        let gate = Arc::clone(&self.gate);
        let outcome = self.write_ordered(port);
        SessionWriteResult {
            revision: self.revision,
            number: self.number,
            gate,
            outcome,
        }
    }

    pub(super) fn write_ordered(
        &self,
        port: &dyn SessionFilePort,
    ) -> Result<(), RestoreSessionError> {
        let mut gate = match self.gate.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if gate.is_some_and(|written| self.number <= written) {
            return Ok(());
        }
        port.write_session(&self.bytes)?;
        *gate = Some(gate.map_or(self.number, |written| written.max(self.number)));
        Ok(())
    }
}

/// The result of running one [`SessionWriteRequest`].
pub struct SessionWriteResult {
    revision: u64,
    number: u64,
    gate: Arc<Mutex<Option<u64>>>,
    outcome: Result<(), RestoreSessionError>,
}

impl SessionWriteResult {
    /// The failure of this write, if it failed.
    pub fn error(&self) -> Option<&RestoreSessionError> {
        self.outcome.as_ref().err()
    }
}
