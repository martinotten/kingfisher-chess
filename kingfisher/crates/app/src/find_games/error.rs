//! Failures of the find games flow.

use std::path::PathBuf;

use crate::filter_games::FilterError;

use super::describe_game::GameId;

/// Why a game search, list or game load failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FindGamesError {
    /// The database path has no usable file name.
    #[error("the database path is not valid")]
    InvalidTarget,
    /// The requested page size is outside the supported range.
    #[error("the page size must be between 1 and {max}")]
    InvalidPageSize {
        /// Largest accepted page size.
        max: usize,
    },
    /// The game filter is invalid.
    #[error("the game filter is invalid: {0}")]
    InvalidFilter(FilterError),
    /// The board condition is invalid.
    #[error("the board condition is invalid: {0}")]
    InvalidCondition(FilterError),
    /// The search text is empty.
    #[error("the search text is empty")]
    EmptySearchText,
    /// The requested game does not exist.
    #[error("game {} was not found", .0.0)]
    GameNotFound(GameId),
    /// The database file does not exist.
    #[error("the database file was not found: {}", .0.display())]
    DatabaseNotFound(PathBuf),
    /// The file is not a Kingfisher database.
    #[error("the file is not a Kingfisher database: {}", .0.display())]
    NotADatabase(PathBuf),
    /// The database file is empty.
    #[error("the database file is empty: {}", .0.display())]
    EmptyDatabaseFile(PathBuf),
    /// The database uses an older format.
    #[error("the database uses an older format: {}", .0.display())]
    OlderFormat(PathBuf),
    /// Another program holds the database file open.
    #[error("the database is in use by another program: {}", .0.display())]
    Locked(PathBuf),
    /// The database folder is read-only.
    #[error("the folder is read-only: {}", .0.display())]
    ReadOnlyFolder(PathBuf),
    /// The disk ran out of space.
    #[error("the disk is full: {}", .0.display())]
    DiskFull(PathBuf),
    /// The operation was cancelled.
    #[error("the operation was cancelled")]
    Cancelled,
    /// The database engine refused the search or could not read a row.
    #[error("the database search failed: {0}")]
    DatabaseFailed(String),
}
