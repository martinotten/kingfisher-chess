//! Keeping one game in a database: as a new game or in place of a stored one.

mod error;
mod port;

use std::path::PathBuf;

pub use error::InsertGameError;
pub use port::InsertGamePort;

/// A game on its way into a database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InsertGameRequest {
    /// Path of the database file.
    pub database: PathBuf,
    /// The stored game this one replaces. Without it the game is added.
    pub replaces: Option<u64>,
    /// The whole game as PGN.
    pub pgn: String,
}
