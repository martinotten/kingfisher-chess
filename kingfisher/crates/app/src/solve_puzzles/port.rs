//! The database and session ports of the puzzle flow.

use std::path::{Path, PathBuf};

use super::describe_filter::PuzzleFilter;
use super::describe_puzzle::{Puzzle, PuzzleDatabaseInfo};
use super::error::SolvePuzzlesError;

/// One request for the next puzzle in a session's random order.
#[derive(Clone, Copy, Debug)]
pub struct NextPuzzleQuery<'a> {
    /// Database to read.
    pub database: &'a Path,
    /// Filter every returned puzzle must match.
    pub filter: &'a PuzzleFilter,
    /// Seed of the session's random order.
    pub seed: u64,
    /// Position in the permutation to continue from.
    pub cursor: u64,
}

/// A puzzle and the cursor to continue after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NextPuzzle {
    /// The chosen puzzle.
    pub puzzle: Puzzle,
    /// Cursor for the following request.
    pub next_cursor: u64,
}

/// Blocking puzzle database storage.
pub trait PuzzleDatabasePort: Send + Sync {
    /// Reads counts, ratings and themes of one database.
    fn info(&self, database: &Path) -> Result<PuzzleDatabaseInfo, SolvePuzzlesError>;

    /// Returns the next matching puzzle in random order without repeats, or
    /// `None` when every matching puzzle was offered.
    fn next_puzzle(
        &self,
        query: NextPuzzleQuery<'_>,
    ) -> Result<Option<NextPuzzle>, SolvePuzzlesError>;

    /// Deletes the database file; a missing file is not an error.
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
    fn quarantine_session(&self, database: &Path) -> Result<PathBuf, SolvePuzzlesError>;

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
