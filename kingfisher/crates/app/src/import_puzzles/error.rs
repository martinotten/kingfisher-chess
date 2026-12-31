//! Failures of the import puzzles flow.

use std::path::PathBuf;

use crate::allow_network::RequestError;

/// Why an import did not complete.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ImportPuzzlesError {
    /// A source or target path has no usable file name.
    #[error("a source or target path is not valid")]
    InvalidTarget,
    /// The source file does not exist.
    #[error("the source file was not found: {}", .0.display())]
    SourceNotFound(PathBuf),
    /// The source file could not be read.
    #[error("the source file could not be read: {}", .0.display())]
    SourceUnreadable(PathBuf),
    /// The compressed source is damaged or not a zstd stream.
    #[error("the compressed source is damaged: {}", .0.display())]
    DamagedSource(PathBuf),
    /// The source holds no line this program can read as a puzzle.
    #[error("the source holds no puzzles: {}", .0.display())]
    NoPuzzles(PathBuf),
    /// A file with the target name already exists.
    #[error("a file with this name already exists: {}", .0.display())]
    AlreadyExists(PathBuf),
    /// The folder that should receive the database does not exist.
    #[error("the folder for the database does not exist: {}", .0.display())]
    MissingFolder(PathBuf),
    /// The folder that should receive the database is read-only.
    #[error("the folder for the database is read-only: {}", .0.display())]
    ReadOnlyFolder(PathBuf),
    /// There was no space left while writing the database.
    #[error("the disk is full: {}", .0.display())]
    DiskFull(PathBuf),
    /// The list could not be downloaded.
    #[error("the list could not be downloaded: {0}")]
    Download(RequestError),
    /// The operation was cancelled.
    #[error("the operation was cancelled")]
    Cancelled,
    /// The database engine refused the import.
    #[error("the database could not be created: {0}")]
    DatabaseFailed(String),
}

impl From<RequestError> for ImportPuzzlesError {
    fn from(error: RequestError) -> Self {
        match error {
            RequestError::Cancelled => Self::Cancelled,
            failed => Self::Download(failed),
        }
    }
}
