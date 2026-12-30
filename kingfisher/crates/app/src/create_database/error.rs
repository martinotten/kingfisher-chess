//! Failures of the create database flow.

use std::path::PathBuf;

/// Why a database could not be created.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CreateDatabaseError {
    /// The target path has no usable file name.
    #[error("the database path is not valid")]
    InvalidTarget,
    /// A file or folder with the target name already exists.
    #[error("a file with this name already exists: {}", .0.display())]
    AlreadyExists(PathBuf),
    /// The folder that should receive the database does not exist.
    #[error("the folder for the database does not exist: {}", .0.display())]
    MissingFolder(PathBuf),
    /// The folder that should receive the database is read-only.
    #[error("the folder for the database is read-only: {}", .0.display())]
    ReadOnlyFolder(PathBuf),
    /// There was no space left for the database file.
    #[error("the disk is full while writing {}", .0.display())]
    DiskFull(PathBuf),
    /// The operation was cancelled.
    #[error("the operation was cancelled")]
    Cancelled,
    /// The filesystem or database engine refused the creation.
    #[error("the database could not be created")]
    Failed,
}
