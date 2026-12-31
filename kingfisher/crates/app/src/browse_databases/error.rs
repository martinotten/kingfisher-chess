//! Errors of database listing and file operations.

use std::path::PathBuf;

/// A database catalogue operation failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ManageDatabasesError {
    /// The folder does not exist or cannot be read.
    #[error("database folder is not readable: {}", .0.display())]
    FolderUnreadable(PathBuf),
    /// A database file could not be read.
    #[error("database cannot be read: {}: {reason}", .path.display())]
    DatabaseUnreadable {
        /// File that failed.
        path: PathBuf,
        /// Engine or adapter detail.
        reason: String,
    },
    /// A new name is empty or names something outside the folder.
    #[error("invalid database name")]
    InvalidName,
    /// The rename target already exists.
    #[error("database already exists: {}", .0.display())]
    AlreadyExists(PathBuf),
    /// The database file is missing or vanished.
    #[error("database not found: {}", .0.display())]
    NotFound(PathBuf),
    /// The database is open in a search, import or export.
    #[error("database is in use: {}", .0.display())]
    InUse(PathBuf),
    /// Moving the database or its WAL file to the trash failed.
    #[error("database could not be moved to the trash: {0}")]
    TrashFailed(String),
    /// Rename or removal failed in the filesystem.
    #[error("database operation failed: {0}")]
    File(String),
    /// The operation was cancelled.
    #[error("the operation was cancelled")]
    Cancelled,
}
