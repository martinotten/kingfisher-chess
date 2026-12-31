//! Failures of the puzzle solving flow.

use std::path::PathBuf;

/// Why a puzzle operation did not complete.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SolvePuzzlesError {
    /// No puzzle database is open.
    #[error("no puzzle database is open")]
    NoDatabase,
    /// Settings or a filter failed validation.
    #[error("the puzzle settings are not valid")]
    InvalidSettings,
    /// The puzzle database file does not exist.
    #[error("the puzzle database was not found: {}", .0.display())]
    DatabaseNotFound(PathBuf),
    /// The file is not a readable puzzle database.
    #[error("the file is not a puzzle database: {}", .0.display())]
    NotADatabase(PathBuf),
    /// The database is an old SQLite puzzle database.
    #[error("the puzzle database uses the old SQLite format")]
    LegacyDatabase(PathBuf),
    /// The database was written by a newer version.
    #[error("the puzzle database uses a newer format: version {version}")]
    NewerDatabase {
        /// Format version found in the file.
        version: u32,
    },
    /// Another program holds the database file open.
    #[error("the puzzle database is in use by another program: {}", .0.display())]
    Locked(PathBuf),
    /// The database folder is read-only.
    #[error("the puzzle database folder is read-only: {}", .0.display())]
    ReadOnlyFolder(PathBuf),
    /// There was no space left on the disk.
    #[error("the disk is full: {}", .0.display())]
    DiskFull(PathBuf),
    /// The database engine refused the operation.
    #[error("the puzzle database operation failed: {0}")]
    DatabaseFailed(String),
    /// The session file could not be read, moved aside or written.
    #[error("the puzzle session file could not be accessed: {}", .0.display())]
    SessionStorage(PathBuf),
    /// The session could not be encoded.
    #[error("the puzzle session could not be encoded: {0}")]
    SessionFailed(String),
    /// The puzzle settings could not be stored.
    #[error("the puzzle settings could not be stored: {0}")]
    SettingsStorage(String),
    /// The move is not legal in the current position.
    #[error("the move is not legal in this position")]
    IllegalMove,
    /// The puzzle is not waiting for a move.
    #[error("the puzzle is not waiting for a move")]
    NotWaiting,
    /// There is no current puzzle.
    #[error("there is no current puzzle")]
    NoPuzzle,
    /// A stored puzzle could not be parsed.
    #[error("the puzzle data is not playable")]
    InvalidPuzzle,
    /// The operation was cancelled.
    #[error("the operation was cancelled")]
    Cancelled,
}
