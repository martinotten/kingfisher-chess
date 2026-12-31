//! Failures of repertoire loading, storage and training.

use std::io;
use std::path::PathBuf;

/// Something went wrong while reading, writing or using a repertoire.
#[derive(Debug, thiserror::Error)]
pub enum PracticeError {
    /// A repertoire or progress file could not be read.
    #[error("could not read {}: {source}", path.display())]
    Read {
        /// Path that could not be read.
        path: PathBuf,
        /// Underlying file system error.
        #[source]
        source: io::Error,
    },
    /// A progress file could not be written.
    #[error("could not write {}: {source}", path.display())]
    Write {
        /// Path that could not be written.
        path: PathBuf,
        /// Underlying file system error.
        #[source]
        source: io::Error,
    },
    /// The progress file is read-only and stays untouched.
    #[error("the progress file is read-only: {}", .0.display())]
    ReadOnly(PathBuf),
    /// An unreadable progress file could not be moved aside.
    #[error("could not move aside {}: {source}", path.display())]
    Backup {
        /// Path that could not be moved aside.
        path: PathBuf,
        /// Underlying file system error.
        #[source]
        source: io::Error,
    },
    /// The progress file could not be encoded.
    #[error("the progress could not be encoded: {0}")]
    Encode(#[from] serde_json::Error),
    /// A background read or write ended without an answer.
    #[error("the background work stopped unexpectedly")]
    Stopped,
    /// There is no card waiting for an answer.
    #[error("there is no card waiting for an answer")]
    NoCurrentCard,
    /// The progress file has no entry for the card.
    #[error("the card has no progress entry")]
    UnknownCard,
}
