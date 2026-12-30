//! Failures of the import games flow.

use std::path::PathBuf;

/// Why an import did not complete.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ImportGamesError {
    /// No source file was named.
    #[error("no source files were given")]
    NoSources,
    /// The database path has no usable file name.
    #[error("the database path is not valid")]
    InvalidTarget,
    /// A source file does not exist.
    #[error("the source file was not found: {}", .0.display())]
    SourceNotFound(PathBuf),
    /// A source file could not be read.
    #[error("the source file could not be read: {}", .0.display())]
    SourceUnreadable(PathBuf),
    /// A compressed source is damaged or not in the expected format.
    #[error("the compressed source is damaged: {}", .0.display())]
    DamagedSource(PathBuf),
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
    /// The database was written by a newer version and is read-only.
    #[error("the database uses a newer format: version {version}")]
    NewerFormat {
        /// Format version found in the file.
        version: u32,
    },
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
    /// The database engine refused the import.
    #[error("the database could not be updated: {0}")]
    DatabaseFailed(String),
}
