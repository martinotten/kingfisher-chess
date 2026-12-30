//! Debounced session writes with snapshot-on-due and backoff.

use std::time::Duration;

use crate::arrange_tabs::Tabs;

use super::error::RestoreSessionError;
use super::port::SessionFilePort;
use super::restore_tabs::RestoredSession;
use super::write_tabs::snapshot_bytes;

const MAX_BACKOFF: Duration = Duration::from_secs(60);

impl RestoredSession {
    /// Marks the session for a debounced write at `now`. The first change
    /// fixes the deadline; the snapshot is built only when the write is due.
    pub fn schedule_save(&mut self, now: Duration) {
        self.dirty = true;
        if self.due_at.is_none() {
            self.due_at = Some(now.saturating_add(self.debounce));
        }
    }

    /// Whether a write is still pending.
    pub const fn is_pending(&self) -> bool {
        self.dirty
    }

    /// Writes a snapshot of the current tabs once the deadline passed.
    /// Returns whether a write happened. Failed writes back off and are
    /// reported only once until a later write succeeds.
    ///
    /// # Errors
    ///
    /// Returns the port's write error on the first failure of a streak.
    pub fn write_due(
        &mut self,
        port: &dyn SessionFilePort,
        tabs: &Tabs,
        now: Duration,
    ) -> Result<bool, RestoreSessionError> {
        if !self.dirty {
            return Ok(false);
        }
        if let Some(retry_at) = self.retry_at {
            if now < retry_at {
                return Ok(false);
            }
        } else if let Some(due) = self.due_at
            && now < due
        {
            return Ok(false);
        }
        let bytes = snapshot_bytes(tabs)?;
        match port.write_session(&bytes) {
            Ok(()) => {
                self.dirty = false;
                self.due_at = None;
                self.retry_at = None;
                self.backoff = self.debounce;
                self.failure_reported = false;
                Ok(true)
            }
            Err(error) => {
                let report = !self.failure_reported;
                self.failure_reported = true;
                self.retry_at = Some(now.saturating_add(self.backoff));
                self.backoff = self.backoff.saturating_mul(2).min(MAX_BACKOFF);
                if report { Err(error) } else { Ok(false) }
            }
        }
    }

    /// Writes the current tabs immediately, for quitting the app.
    ///
    /// # Errors
    ///
    /// Returns a port error when the write fails.
    pub fn flush(
        &mut self,
        port: &dyn SessionFilePort,
        tabs: &Tabs,
    ) -> Result<(), RestoreSessionError> {
        let bytes = snapshot_bytes(tabs)?;
        port.write_session(&bytes)?;
        self.dirty = false;
        self.due_at = None;
        self.retry_at = None;
        self.backoff = self.debounce;
        self.failure_reported = false;
        Ok(())
    }
}
