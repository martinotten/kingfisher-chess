//! Deleting a database and its session as a blocking job.

use std::path::PathBuf;
use std::sync::Arc;

use crate::run_jobs::Cancel;

use super::error::SolvePuzzlesError;
use super::port::{PuzzleDatabasePort, PuzzleSessionPort};
use super::write_session::WriteGate;

/// A request to delete one database file and its session file.
pub struct DeletePuzzleRequest {
    pub(super) job: u64,
    pub(super) database: PathBuf,
    pub(super) gate: WriteGate,
    pub(super) number: u64,
    pub(super) memory_only: bool,
    pub(super) databases: Arc<dyn PuzzleDatabasePort>,
    pub(super) sessions: Arc<dyn PuzzleSessionPort>,
}

/// Result of one delete job.
pub struct DeletePuzzleResult {
    pub(super) job: u64,
    pub(super) outcome: Result<(), SolvePuzzlesError>,
}

impl DeletePuzzleRequest {
    /// Runs the blocking deletion; a newer-format session stays untouched.
    pub fn run(self, cancel: &Cancel) -> DeletePuzzleResult {
        let outcome = self.delete(cancel);
        DeletePuzzleResult {
            job: self.job,
            outcome,
        }
    }

    fn delete(&self, cancel: &Cancel) -> Result<(), SolvePuzzlesError> {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        self.databases.delete_database(&self.database)?;
        if self.memory_only {
            return Ok(());
        }
        self.gate
            .delete_ordered(self.number, self.sessions.as_ref(), &self.database)
    }
}
