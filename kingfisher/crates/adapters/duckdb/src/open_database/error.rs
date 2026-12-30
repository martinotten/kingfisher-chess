//! Failures while checking or opening a database file.

use std::path::PathBuf;

/// Why a database file could not be opened.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    /// The file does not exist.
    #[error("the database file was not found: {}", .0.display())]
    NotFound(PathBuf),
    /// The path is not a regular file.
    #[error("the path is not a regular file: {}", .0.display())]
    NotAFile(PathBuf),
    /// The file is not a DuckDB database.
    #[error("the file is not a DuckDB database: {}", .0.display())]
    NotADatabase(PathBuf),
    /// The file is empty.
    #[error("the database file is empty: {}", .0.display())]
    EmptyFile(PathBuf),
    /// The file is a database in an older format.
    #[error("the database uses an older format: {}", .0.display())]
    OlderFormat(PathBuf),
    /// The format version marker is missing or not a number.
    #[error("the database has no readable format version: {}", .0.display())]
    InvalidFormat(PathBuf),
    /// Another process holds a conflicting lock on the file.
    #[error("the database is in use by another program: {}", .0.display())]
    Locked(PathBuf),
    /// The folder or file cannot be written.
    #[error("the database location is read-only: {}", .0.display())]
    ReadOnlyFolder(PathBuf),
    /// The file was opened read-only and cannot be written.
    #[error("the database is open read-only: {}", .0.display())]
    ReadOnly(PathBuf),
    /// There was no space left on the filesystem.
    #[error("the disk is full: {}", .0.display())]
    DiskFull(PathBuf),
    /// The database engine refused the operation.
    #[error("the database operation failed for {}: {}", .0.display(), .1)]
    Failed(PathBuf, String),
}
