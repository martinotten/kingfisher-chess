//! Failures of the export games flow.

use std::path::PathBuf;

use super::describe_request::GameId;

/// Why an export did not complete.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExportGamesError {
    /// A path has no usable file name.
    #[error("the path is not valid")]
    InvalidTarget,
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
    /// A folder needed for the export is read-only.
    #[error("the folder is read-only: {}", .0.display())]
    ReadOnlyFolder(PathBuf),
    /// The target file is read-only.
    #[error("the target file is read-only: {}", .0.display())]
    TargetReadOnly(PathBuf),
    /// There was no space left for the target file.
    #[error("the disk is full while writing {}", .0.display())]
    DiskFull(PathBuf),
    /// A selected game does not exist.
    #[error("game {0:?} was not found")]
    GameNotFound(GameId),
    /// The operation was cancelled.
    #[error("the operation was cancelled")]
    Cancelled,
    /// The database or target could not be read or written.
    #[error("the export failed: {0}")]
    Failed(String),
}
