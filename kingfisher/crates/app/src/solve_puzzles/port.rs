//! The database and session ports of the puzzle flow.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use crate::run_jobs::Cancel;

use super::describe_filter::PuzzleFilter;
use super::describe_puzzle::{Puzzle, PuzzleDatabaseInfo, PuzzleId};
use super::error::SolvePuzzlesError;

/// A request for the next puzzle in a session's random order.
#[derive(Clone, Copy, Debug)]
pub struct NextPuzzleQuery<'a> {
    /// Filter every returned puzzle must match.
    pub filter: &'a PuzzleFilter,
    /// Seed of the session's random order.
    pub seed: u64,
    /// Position in the shuffled matching list to continue from.
    pub cursor: u64,
    /// Puzzle keys that are already answered and must not be returned.
    pub exclude: &'a BTreeSet<PuzzleId>,
}

/// A puzzle and the cursor to continue after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NextPuzzle {
    /// The chosen puzzle.
    pub puzzle: Puzzle,
    /// Cursor for the following request.
    pub next_cursor: u64,
}

/// Answer to one next-puzzle query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextPuzzleAnswer {
    /// The next matching puzzle in the shuffled list.
    Puzzle(NextPuzzle),
    /// The shuffled list is used up.
    Exhausted {
        /// Number of puzzles matching the filter.
        match_count: u64,
    },
}

/// One opened puzzle database with its summary and owned handle.
pub struct OpenedPuzzleDatabase {
    /// Summary shown for the database before solving starts.
    pub info: PuzzleDatabaseInfo,
    /// Owned handle; dropping it releases the file.
    pub handle: Arc<dyn PuzzleDatabaseHandle>,
}

/// One open puzzle database handle.
pub trait PuzzleDatabaseHandle: Send + Sync {
    /// Answers the next puzzle query from the handle's current match list.
    ///
    /// # Errors
    ///
    /// Returns a typed database, cancellation or puzzle data error.
    fn next_puzzle(
        &self,
        query: NextPuzzleQuery<'_>,
        cancel: &Cancel,
    ) -> Result<NextPuzzleAnswer, SolvePuzzlesError>;
}

/// Blocking puzzle database storage.
pub trait PuzzleDatabasePort: Send + Sync {
    /// Opens a database read-only and returns its summary and handle.
    ///
    /// # Errors
    ///
    /// Returns a typed attitude error for missing, unreadable, legacy or newer
    /// database files.
    fn open(
        &self,
        database: &Path,
        cancel: &Cancel,
    ) -> Result<OpenedPuzzleDatabase, SolvePuzzlesError>;

    /// Deletes the database file; a missing file is not an error.
    ///
    /// # Errors
    ///
    /// Returns a typed storage error when the file cannot be removed.
    fn delete_database(&self, database: &Path) -> Result<(), SolvePuzzlesError>;
}

/// Blocking storage of one session file per database.
pub trait PuzzleSessionPort: Send + Sync {
    /// Reads the stored session bytes, or `None` when none exists.
    ///
    /// # Errors
    ///
    /// Returns a typed storage error when the file exists but cannot be read.
    fn read_session(&self, database: &Path) -> Result<Option<Vec<u8>>, SolvePuzzlesError>;

    /// Renames an unreadable session file to a free backup name.
    ///
    /// # Errors
    ///
    /// Returns a typed storage error when the file cannot be renamed.
    fn quarantine_session(&self, database: &Path) -> Result<std::path::PathBuf, SolvePuzzlesError>;

    /// Atomically replaces the stored session bytes.
    ///
    /// # Errors
    ///
    /// Returns a typed storage error when the bytes cannot be written.
    fn write_session(&self, database: &Path, bytes: &[u8]) -> Result<(), SolvePuzzlesError>;

    /// Deletes the stored session file; a missing file is not an error.
    ///
    /// # Errors
    ///
    /// Returns a typed storage error when the file cannot be removed.
    fn delete_session(&self, database: &Path) -> Result<(), SolvePuzzlesError>;
}
