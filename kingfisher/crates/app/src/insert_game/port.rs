//! What a database must offer to take in a single game.

use super::InsertGameRequest;
use super::error::InsertGameError;

/// Writes single games into database files.
pub trait InsertGamePort: Send + Sync {
    /// Writes one game and returns its number in the database.
    ///
    /// A new game that the database already holds is not written twice; the
    /// number is that of the stored game.
    ///
    /// # Errors
    ///
    /// Returns an error when the database is unchanged.
    fn insert_game(&self, request: &InsertGameRequest) -> Result<u64, InsertGameError>;
}
