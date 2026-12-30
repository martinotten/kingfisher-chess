//! State operations of the puzzle flow; all port I/O lives in requests.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::describe_filter::PuzzleFilter;
use super::describe_puzzle::{Puzzle, PuzzleDatabaseInfo};
use super::describe_session::{PuzzleOutcome, PuzzleState};
use super::error::SolvePuzzlesError;
use super::request_delete::{DeletePuzzleRequest, DeletePuzzleResult};
use super::store_settings::{PuzzleSettings, SettingsLoad};
use super::write_session::{
    SessionSnapshot, SessionWriteRequest, SessionWriteResult, SessionWriter,
};
use super::{OpenPuzzleRequest, OpenPuzzleResult, OpenSession, SessionNotice, SolvePuzzles};
use crate::remember_choice::{ChoiceStore, StoreError};

impl SolvePuzzles {
    pub(super) fn touch(&mut self) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        self.revision
    }

    /// Requests opening a database and loading its stored session.
    pub fn request_open(&mut self, database: &Path, seed: u64) -> OpenPuzzleRequest {
        let revision = self.touch();
        OpenPuzzleRequest {
            revision,
            database: database.to_path_buf(),
            seed,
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
        if result.revision != self.revision {
            return Ok(());
        }
        let OpenPuzzleResult {
            database, outcome, ..
        } = result;
        match outcome {
            Ok(opened) => {
                self.open = Some(OpenSession {
                    database,
                    session: opened.session,
                    info: opened.info,
                    handle: opened.handle,
                    memory_only: opened.memory_only,
                    notice: opened.notice,
                });
                self.writer = SessionWriter::new();
                self.touch();
                Ok(())
            }
            Err(error) => {
                self.touch();
                Err(error)
            }
        }
    }

    /// Closes the open database and drops its handle.
    pub fn close_database(&mut self) {
        self.open = None;
        self.writer = SessionWriter::new();
        self.touch();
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
        if old_filter != new_filter
            && let Some(open) = &mut self.open
        {
            open.session.apply_filter(new_filter);
            self.writer.changed(Some(now));
        }
        self.settings = settings;
        self.touch();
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
        if let Some(open) = &mut self.open {
            open.session.apply_filter(filter);
            self.writer.changed(Some(now));
        }
        self.touch();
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
        self.writer = SessionWriter::new();
        let revision = self.touch();
        Ok(DeletePuzzleRequest {
            revision,
            database: open.database,
            memory_only: open.memory_only,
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
        if result.revision != self.revision {
            return Ok(());
        }
        match result.outcome {
            Ok(()) => Ok(()),
            Err(error) => {
                self.touch();
                Err(error)
            }
        }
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
        let Some(open) = &self.open else {
            return Ok(None);
        };
        self.writer.take_request(
            SessionSnapshot {
                session: &open.session,
                database: &open.database,
                sessions: Arc::clone(&self.sessions),
                memory_only: open.memory_only,
            },
            now,
        )
    }

    /// Takes an immediate session write request for closing the program.
    ///
    /// # Errors
    ///
    /// Returns an encoding or missing-database error.
    pub fn take_flush_request(&mut self) -> Result<Option<SessionWriteRequest>, SolvePuzzlesError> {
        let Some(open) = &self.open else {
            return Ok(None);
        };
        self.writer.take_flush_request(SessionSnapshot {
            session: &open.session,
            database: &open.database,
            sessions: Arc::clone(&self.sessions),
            memory_only: open.memory_only,
        })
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
        self.writer.take_result(result)
    }

    /// Whether the session has changes not yet written.
    pub const fn is_session_pending(&self) -> bool {
        self.writer.is_pending()
    }

    /// Time of the next debounced session save, when one is scheduled.
    pub const fn session_save_deadline(&self) -> Option<Duration> {
        self.writer.deadline()
    }

    /// Reads remembered settings into the flow without touching the session.
    pub fn load_settings(&mut self, store: &dyn ChoiceStore) -> SettingsLoad {
        let loaded = PuzzleSettings::load(store);
        self.settings = loaded.settings.clone();
        self.touch();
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
