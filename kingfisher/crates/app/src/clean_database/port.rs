//! What a database must offer to be cleaned.

use std::path::Path;

use super::error::CleanDatabaseError;
use crate::run_jobs::Cancel;

/// What cleaning up changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CleanReport {
    /// Games without moves, comments or a position of their own that were deleted.
    pub empty_games: u64,
    /// Size of the file before, in bytes.
    pub bytes_before: u64,
    /// Size of the file now, in bytes.
    pub bytes_after: u64,
}

/// Deletes games and frees space in database files.
pub trait CleanDatabasePort: Send + Sync {
    /// Deletes games by their numbers and returns how many there were.
    ///
    /// # Errors
    ///
    /// Returns an error when nothing was deleted.
    fn delete_games(&self, database: &Path, games: &[u64]) -> Result<u64, CleanDatabaseError>;

    /// Deletes empty games and writes the file anew without unused space.
    ///
    /// # Errors
    ///
    /// Returns an error when the file was not made smaller. It is complete in every case.
    fn clean_up(&self, database: &Path, cancel: &Cancel)
    -> Result<CleanReport, CleanDatabaseError>;
}
