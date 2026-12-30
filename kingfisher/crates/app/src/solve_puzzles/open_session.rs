//! Opening a database and loading its stored session as one blocking job.

use std::path::PathBuf;
use std::sync::Arc;

use crate::run_jobs::Cancel;

use super::SessionNotice;
use super::describe_filter::PuzzleFilter;
use super::describe_puzzle::PuzzleDatabaseInfo;
use super::describe_session::PuzzleSession;
use super::error::SolvePuzzlesError;
use super::port::{PuzzleDatabaseHandle, PuzzleDatabasePort, PuzzleSessionPort};
use super::store_session::{ParsedSession, parse_session};

/// A request to open one database and restore its session file.
pub struct OpenPuzzleRequest {
    pub(super) job: u64,
    pub(super) database_epoch: u64,
    pub(super) database: PathBuf,
    pub(super) seed: u64,
    pub(super) filter: PuzzleFilter,
    pub(super) databases: Arc<dyn PuzzleDatabasePort>,
    pub(super) sessions: Arc<dyn PuzzleSessionPort>,
}

/// Result of opening a database and loading its session.
pub struct OpenPuzzleResult {
    pub(super) job: u64,
    pub(super) database_epoch: u64,
    pub(super) database: PathBuf,
    pub(super) outcome: Result<OpenedPuzzle, SolvePuzzlesError>,
}

pub(super) struct OpenedPuzzle {
    pub(super) info: PuzzleDatabaseInfo,
    pub(super) handle: Arc<dyn PuzzleDatabaseHandle>,
    pub(super) session: PuzzleSession,
    pub(super) memory_only: bool,
    pub(super) notice: Option<SessionNotice>,
}

impl OpenPuzzleRequest {
    /// Runs the blocking open, session read and quarantine checks.
    pub fn run(self, cancel: &Cancel) -> OpenPuzzleResult {
        let outcome = self.open(cancel);
        OpenPuzzleResult {
            job: self.job,
            database_epoch: self.database_epoch,
            database: self.database,
            outcome,
        }
    }

    fn open(&self, cancel: &Cancel) -> Result<OpenedPuzzle, SolvePuzzlesError> {
        check_cancelled(cancel)?;
        let opened = self.databases.open(&self.database, cancel)?;
        check_cancelled(cancel)?;
        let (session, memory_only, notice) = self.load_session()?;
        Ok(OpenedPuzzle {
            info: opened.info,
            handle: opened.handle,
            session,
            memory_only,
            notice,
        })
    }

    fn load_session(
        &self,
    ) -> Result<(PuzzleSession, bool, Option<SessionNotice>), SolvePuzzlesError> {
        let Some(bytes) = self.sessions.read_session(&self.database)? else {
            return Ok((
                PuzzleSession::new(self.filter.clone(), self.seed),
                false,
                None,
            ));
        };
        match parse_session(&bytes) {
            ParsedSession::Valid(session) => Ok((*session, false, None)),
            ParsedSession::Newer(version) => Ok((
                PuzzleSession::new(self.filter.clone(), self.seed),
                true,
                Some(SessionNotice::NewerFormat { version }),
            )),
            ParsedSession::Unreadable => {
                let backup = self.sessions.quarantine_session(&self.database)?;
                Ok((
                    PuzzleSession::new(self.filter.clone(), self.seed),
                    false,
                    Some(SessionNotice::UnreadableFile { backup }),
                ))
            }
        }
    }
}

/// Cancelled now, so opening stops before any file is touched.
fn check_cancelled(cancel: &Cancel) -> Result<(), SolvePuzzlesError> {
    if cancel.is_cancelled() {
        Err(SolvePuzzlesError::Cancelled)
    } else {
        Ok(())
    }
}
