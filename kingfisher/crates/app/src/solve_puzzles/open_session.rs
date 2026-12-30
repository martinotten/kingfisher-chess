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
    pub(super) database: PathBuf,
    pub(super) seed: u64,
    pub(super) pending_session: Option<Vec<u8>>,
    pub(super) filter: PuzzleFilter,
    pub(super) databases: Arc<dyn PuzzleDatabasePort>,
    pub(super) sessions: Arc<dyn PuzzleSessionPort>,
}

/// Result of opening a database and loading its session.
pub struct OpenPuzzleResult {
    pub(super) job: u64,
    pub(super) database: PathBuf,
    pub(super) outcome: Result<OpenedPuzzle, SolvePuzzlesError>,
}

pub(super) struct OpenedPuzzle {
    pub(super) info: PuzzleDatabaseInfo,
    pub(super) handle: Arc<dyn PuzzleDatabaseHandle>,
    pub(super) session: PuzzleSession,
    pub(super) memory_only: bool,
    pub(super) notice: Option<SessionNotice>,
    pub(super) from_pending: bool,
}

struct LoadedSession {
    session: PuzzleSession,
    memory_only: bool,
    notice: Option<SessionNotice>,
    from_pending: bool,
}

impl OpenPuzzleRequest {
    /// Runs the blocking open, session read and quarantine checks.
    pub fn run(self, cancel: &Cancel) -> OpenPuzzleResult {
        let outcome = self.open(cancel);
        OpenPuzzleResult {
            job: self.job,
            database: self.database,
            outcome,
        }
    }

    fn open(&self, cancel: &Cancel) -> Result<OpenedPuzzle, SolvePuzzlesError> {
        check_cancelled(cancel)?;
        let opened = self.databases.open(&self.database, cancel)?;
        check_cancelled(cancel)?;
        let loaded = self.load_session()?;
        Ok(OpenedPuzzle {
            info: opened.info,
            handle: opened.handle,
            session: loaded.session,
            memory_only: loaded.memory_only,
            notice: loaded.notice,
            from_pending: loaded.from_pending,
        })
    }

    fn load_session(&self) -> Result<LoadedSession, SolvePuzzlesError> {
        if let Some(pending) = &self.pending_session
            && let Some(loaded) = self.load_pending(pending)?
        {
            return Ok(loaded);
        }
        self.load_disk()
    }

    fn load_pending(&self, pending: &[u8]) -> Result<Option<LoadedSession>, SolvePuzzlesError> {
        if let Some(disk) = self.sessions.read_session(&self.database)?
            && let ParsedSession::Newer(version) = parse_session(&disk)
        {
            return Ok(Some(LoadedSession {
                session: PuzzleSession::new(self.filter.clone(), self.seed),
                memory_only: true,
                notice: Some(SessionNotice::NewerFormat { version }),
                from_pending: false,
            }));
        }
        if let ParsedSession::Valid(session) = parse_session(pending) {
            return Ok(Some(LoadedSession {
                session: *session,
                memory_only: false,
                notice: None,
                from_pending: true,
            }));
        }
        Ok(None)
    }

    fn load_disk(&self) -> Result<LoadedSession, SolvePuzzlesError> {
        let Some(bytes) = self.sessions.read_session(&self.database)? else {
            return Ok(new_session(self.filter.clone(), self.seed, false, None));
        };
        match parse_session(&bytes) {
            ParsedSession::Valid(session) => Ok(LoadedSession {
                session: *session,
                memory_only: false,
                notice: None,
                from_pending: false,
            }),
            ParsedSession::Newer(version) => Ok(new_session(
                self.filter.clone(),
                self.seed,
                true,
                Some(SessionNotice::NewerFormat { version }),
            )),
            ParsedSession::Unreadable => {
                let backup = self.sessions.quarantine_session(&self.database)?;
                Ok(new_session(
                    self.filter.clone(),
                    self.seed,
                    false,
                    Some(SessionNotice::UnreadableFile { backup }),
                ))
            }
        }
    }
}

fn new_session(
    filter: PuzzleFilter,
    seed: u64,
    memory_only: bool,
    notice: Option<SessionNotice>,
) -> LoadedSession {
    LoadedSession {
        session: PuzzleSession::new(filter, seed),
        memory_only,
        notice,
        from_pending: false,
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
