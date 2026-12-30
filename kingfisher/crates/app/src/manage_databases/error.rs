//! Errors of database listing and file operations.

use std::path::PathBuf;

/// A database management operation failed.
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
    /// Rename or removal failed in the filesystem.
    #[error("database operation failed: {0}")]
    File(String),
    /// The operation was cancelled.
    #[error("cancelled")]
    Cancelled,
}
