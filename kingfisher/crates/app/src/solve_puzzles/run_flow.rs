//! State operations of the puzzle flow; all port I/O lives in requests.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::describe_filter::PuzzleFilter;
use super::describe_puzzle::{Puzzle, PuzzleDatabaseInfo};
use super::describe_session::{PuzzleOutcome, PuzzleState};
use super::error::SolvePuzzlesError;
use super::request_delete::{DeletePuzzleRequest, DeletePuzzleResult};
use super::store_session::encode_session;
use super::store_settings::{PuzzleSettings, SettingsLoad};
use super::write_session::{
    SESSION_DEBOUNCE_MS, SessionSnapshot, SessionWriteRequest, SessionWriteResult, SessionWriter,
    WriteGate,
};
use super::{
    ClosedSession, OpenPuzzleRequest, OpenPuzzleResult, OpenSession, SessionNotice, SolvePuzzles,
};
use crate::remember_choice::{ChoiceStore, StoreError};

const MAX_CLOSED_RETRY: Duration = Duration::from_secs(60);

impl SolvePuzzles {
    /// Requests opening a database and loading its stored session.
    pub fn request_open(&mut self, database: &Path, seed: u64) -> OpenPuzzleRequest {
        self.open_job = self.open_job.wrapping_add(1);
        let pending_session = self
            .closed_sessions
            .iter()
            .rev()
            .find(|closed| closed.database == database)
            .and_then(|closed| closed.bytes.clone());
        OpenPuzzleRequest {
            job: self.open_job,
            database: database.to_path_buf(),
            seed,
            pending_session,
            filter: self.settings.filter(),
            databases: Arc::clone(&self.databases),
            sessions: Arc::clone(&self.sessions),
        }
    }

    /// Applies an open result when it still belongs to the current state.
    ///
    /// # Errors
    ///
    /// Returns the open error stored in the result.
    pub fn apply_open_result(&mut self, result: OpenPuzzleResult) -> Result<(), SolvePuzzlesError> {
        if result.job != self.open_job {
            return Ok(());
        }
        let OpenPuzzleResult {
            database, outcome, ..
        } = result;
        match outcome {
            Ok(opened) => {
                self.detach_current_session();
                if opened.memory_only {
                    self.closed_sessions
                        .retain(|closed| closed.database != database);
                } else if opened.from_pending {
                    self.retire_closed_for_open(&database);
                }
                let gate = self
                    .write_gates
                    .entry(database.clone())
                    .or_insert_with(WriteGate::new)
                    .clone();
                self.open = Some(OpenSession {
                    database,
                    session: opened.session,
                    info: opened.info,
                    handle: opened.handle,
                    memory_only: opened.memory_only,
                    notice: opened.notice,
                });
                self.writer = SessionWriter::with_gate(gate);
                if opened.from_pending {
                    self.writer.mark_pending();
                }
                self.database_epoch = self.database_epoch.wrapping_add(1);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn detach_current_session(&mut self) {
        let Some(open) = self.open.take() else {
            return;
        };
        let writer = std::mem::take(&mut self.writer);
        if open.memory_only || !writer.is_pending() {
            return;
        }
        let Ok(bytes) = encode_session(&open.session) else {
            return;
        };
        self.retire_closed_for_open(&open.database);
        self.closed_sessions.push(ClosedSession {
            database: open.database,
            bytes: Some(bytes),
            writer,
            retry_at: None,
            attempted_at: None,
            backoff: Duration::from_millis(SESSION_DEBOUNCE_MS),
        });
    }

    fn retire_closed_for_open(&mut self, database: &Path) {
        let mut kept = Vec::new();
        for mut closed in self.closed_sessions.drain(..) {
            if closed.database != database {
                kept.push(closed);
                continue;
            }
            if closed.writer.is_writing() {
                closed.bytes = None;
                kept.push(closed);
            }
        }
        self.closed_sessions = kept;
    }

    /// Closes the open database and drops its handle.
    pub fn close_database(&mut self) {
        self.detach_current_session();
        self.writer = SessionWriter::new();
        self.database_epoch = self.database_epoch.wrapping_add(1);
        self.open_job = self.open_job.wrapping_add(1);
    }

    /// The open database path, if any.
    pub fn database(&self) -> Option<&Path> {
        self.open.as_ref().map(|open| open.database.as_path())
    }

    /// Summary of the open database, if any.
    pub fn database_info(&self) -> Option<&PuzzleDatabaseInfo> {
        self.open.as_ref().map(|open| &open.info)
    }

    /// What to tell the user after opening the session file.
    pub fn notice(&self) -> Option<&SessionNotice> {
        self.open.as_ref().and_then(|open| open.notice.as_ref())
    }

    /// Takes the current notice so it is reported only once.
    pub fn take_notice(&mut self) -> Option<SessionNotice> {
        self.open.as_mut().and_then(|open| open.notice.take())
    }

    /// The active session, if a database is open.
    pub fn session(&self) -> Option<&super::describe_session::PuzzleSession> {
        self.open.as_ref().map(|open| &open.session)
    }

    /// The current puzzle state, if a database is open.
    pub fn state(&self) -> Option<&PuzzleState> {
        self.session().map(|session| session.state())
    }

    /// The current or last puzzle, if any.
    pub fn current(&self) -> Option<&Puzzle> {
        self.session().and_then(|session| session.current())
    }

    /// The recorded result of a puzzle in the active session.
    pub fn outcome_for(&self, puzzle_id: &super::PuzzleId) -> Option<PuzzleOutcome> {
        self.session()
            .and_then(|session| session.outcome_for(puzzle_id))
    }

    /// Validates and applies settings, resetting the active filter when its
    /// range or themes changed while keeping recorded results.
    ///
    /// # Errors
    ///
    /// Returns [`SolvePuzzlesError::InvalidSettings`] for an unusable range or
    /// theme list.
    pub fn set_settings(
        &mut self,
        settings: PuzzleSettings,
        now: Duration,
    ) -> Result<(), SolvePuzzlesError> {
        if !settings.is_valid() {
            return Err(SolvePuzzlesError::InvalidSettings);
        }
        let old_filter = self.settings.filter();
        let new_filter = settings.filter();
        if old_filter != new_filter {
            self.filter_epoch = self.filter_epoch.wrapping_add(1);
            if let Some(open) = &mut self.open {
                open.session.apply_filter(new_filter);
                self.writer.changed(Some(now));
            }
        }
        self.settings = settings;
        Ok(())
    }

    /// Applies only a new filter, updating the matching settings fields.
    ///
    /// # Errors
    ///
    /// Returns [`SolvePuzzlesError::InvalidSettings`] for an invalid filter.
    pub fn apply_filter(
        &mut self,
        filter: PuzzleFilter,
        now: Duration,
    ) -> Result<(), SolvePuzzlesError> {
        if !filter.is_valid() {
            return Err(SolvePuzzlesError::InvalidSettings);
        }
        self.settings.range = filter.range;
        self.settings.themes = filter.themes.clone();
        self.filter_epoch = self.filter_epoch.wrapping_add(1);
        if let Some(open) = &mut self.open {
            open.session.apply_filter(filter);
            self.writer.changed(Some(now));
        }
        Ok(())
    }

    /// Takes a request to delete the open database and its session file.
    ///
    /// # Errors
    ///
    /// Returns [`SolvePuzzlesError::NoDatabase`] when no database is open.
    pub fn request_delete(&mut self) -> Result<DeletePuzzleRequest, SolvePuzzlesError> {
        let Some(open) = self.open.take() else {
            return Err(SolvePuzzlesError::NoDatabase);
        };
        let gate = self.writer.gate();
        let number = gate.allocate();
        self.closed_sessions
            .retain(|closed| closed.database != open.database);
        self.writer = SessionWriter::new();
        self.database_epoch = self.database_epoch.wrapping_add(1);
        self.delete_job = self.delete_job.wrapping_add(1);
        Ok(DeletePuzzleRequest {
            job: self.delete_job,
            database: open.database,
            memory_only: open.memory_only,
            gate,
            number,
            databases: Arc::clone(&self.databases),
            sessions: Arc::clone(&self.sessions),
        })
    }

    /// Applies a finished delete job when it belongs to the current state.
    ///
    /// # Errors
    ///
    /// Returns the delete error stored in the result.
    pub fn apply_delete_result(
        &mut self,
        result: DeletePuzzleResult,
    ) -> Result<(), SolvePuzzlesError> {
        if result.job != self.delete_job {
            return Ok(());
        }
        result.outcome
    }

    /// Takes a debounced session write request when it is due.
    ///
    /// # Errors
    ///
    /// Returns an encoding or missing-database error.
    pub fn take_session_write_request(
        &mut self,
        now: Duration,
    ) -> Result<Option<SessionWriteRequest>, SolvePuzzlesError> {
        if let Some(open) = &self.open {
            let request = self.writer.take_request(
                SessionSnapshot {
                    session: &open.session,
                    database: &open.database,
                    sessions: Arc::clone(&self.sessions),
                    memory_only: open.memory_only,
                },
                now,
            )?;
            if request.is_some() {
                return Ok(request);
            }
        }
        self.take_closed_write(Some(now))
    }

    /// Takes an immediate session write request for closing the program.
    ///
    /// # Errors
    ///
    /// Returns an encoding or missing-database error.
    pub fn take_flush_request(&mut self) -> Result<Option<SessionWriteRequest>, SolvePuzzlesError> {
        if let Some(open) = &self.open {
            let request = self.writer.take_flush_request(SessionSnapshot {
                session: &open.session,
                database: &open.database,
                sessions: Arc::clone(&self.sessions),
                memory_only: open.memory_only,
            })?;
            if request.is_some() {
                return Ok(request);
            }
        }
        self.take_closed_write(None)
    }

    fn take_closed_write(
        &mut self,
        now: Option<Duration>,
    ) -> Result<Option<SessionWriteRequest>, SolvePuzzlesError> {
        let sessions = Arc::clone(&self.sessions);
        for closed in &mut self.closed_sessions {
            if closed.writer.is_writing() {
                continue;
            }
            if let Some(now) = now
                && closed.retry_at.is_some_and(|retry_at| now < retry_at)
            {
                continue;
            }
            let Some(bytes) = closed.bytes.as_deref() else {
                continue;
            };
            let request =
                closed
                    .writer
                    .take_raw_request(&closed.database, bytes, Arc::clone(&sessions));
            if now.is_some() {
                closed.attempted_at = now;
            }
            return Ok(Some(request));
        }
        Ok(None)
    }

    /// Applies a finished session write, reporting a failure once.
    ///
    /// # Errors
    ///
    /// Returns the write error the first time it happens.
    pub fn take_session_write_result(
        &mut self,
        result: SessionWriteResult,
    ) -> Result<bool, SolvePuzzlesError> {
        if self.writer.matches(&result) {
            return self.writer.take_result(result);
        }
        let Some(index) = self
            .closed_sessions
            .iter()
            .position(|closed| closed.writer.matches(&result))
        else {
            return Ok(false);
        };
        let failed = result.failed();
        let (outcome, remove) = {
            let Some(closed) = self.closed_sessions.get_mut(index) else {
                return Ok(false);
            };
            let outcome = closed.writer.take_result(result);
            let mut remove = false;
            if failed {
                let base = closed.attempted_at.unwrap_or_default();
                closed.retry_at = Some(base.saturating_add(closed.backoff));
                closed.backoff = closed.backoff.saturating_mul(2).min(MAX_CLOSED_RETRY);
                remove = closed.bytes.is_none();
            } else if !closed.writer.is_pending() {
                remove = true;
            }
            (outcome, remove)
        };
        if remove {
            let _ = self.closed_sessions.remove(index);
        }
        outcome
    }

    /// Whether the session has changes not yet written.
    pub fn is_session_pending(&self) -> bool {
        self.writer.is_pending() || !self.closed_sessions.is_empty()
    }

    /// Time of the next debounced session save, when one is scheduled.
    pub const fn session_save_deadline(&self) -> Option<Duration> {
        self.writer.deadline()
    }

    /// Reads remembered settings into the flow without touching the session.
    pub fn load_settings(&mut self, store: &dyn ChoiceStore) -> SettingsLoad {
        let loaded = PuzzleSettings::load(store);
        if loaded.settings.filter() != self.settings.filter() {
            self.filter_epoch = self.filter_epoch.wrapping_add(1);
        }
        self.settings = loaded.settings.clone();
        loaded
    }

    /// Stores the current settings.
    ///
    /// # Errors
    ///
    /// Returns the store error when the choice cannot be written.
    pub fn save_settings(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        self.settings.save(store)
    }
}
