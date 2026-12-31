//! Failures of the explore position flow.

use std::path::PathBuf;

use crate::filter_games::FilterError;

/// Why exploring a position failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExplorePositionError {
    /// The database path has no usable file name.
    #[error("the database path is not valid")]
    InvalidTarget,
    /// The game filter is invalid.
    #[error("the game filter is invalid: {0}")]
    InvalidFilter(FilterError),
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
    /// The database engine refused the search.
    #[error("the database search failed: {0}")]
    DatabaseFailed(String),
}
