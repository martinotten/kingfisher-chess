//! Failures while reading or selecting a PGN game.

use std::io;
use std::path::PathBuf;

use crate::locate_game::LocateGameError;

/// Why a game could not be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenGameError {
    /// The file does not exist or vanished before it could be opened.
    #[error("file not found: {}", .0.display())]
    NotFound(PathBuf),
    /// The path is a directory.
    #[error("path is a directory: {}", .0.display())]
    IsDirectory(PathBuf),
    /// The path is not a regular file.
    #[error("path is not a regular file: {}", .0.display())]
    NotAFile(PathBuf),
    /// The file could not be read because permission was denied.
    #[error("permission denied: {}", .0.display())]
    PermissionDenied(PathBuf),
    /// The file is larger than the supported 2 GB limit.
    #[error("file is larger than 2 GB ({} bytes): {}", .size, .path.display())]
    TooLarge {
        /// Path of the oversized file.
        path: PathBuf,
        /// Size reported by the file system.
        size: u64,
    },
    /// The file starts with a UTF-16 byte order mark.
    #[error("UTF-16 encoded files are not supported: {}", .0.display())]
    Utf16(PathBuf),
    /// The requested game index does not exist in the file.
    #[error("game {} does not exist (the file has {} games)", .index + 1, .count)]
    GameOutOfRange {
        /// Zero-based requested index.
        index: usize,
        /// Number of games in the file.
        count: usize,
    },
    /// Pasted text contained no game or position.
    #[error("the pasted text contains no game")]
    NoGame,
    /// Pasted text looked like a FEN but is not playable.
    #[error("invalid FEN: {0}")]
    InvalidFen(String),
    /// A command line or dropped URL is not a local file.
    #[error("unsupported URL: {0}")]
    UnsupportedUrl(String),
    /// A command line path is empty or contains a NUL byte.
    #[error("invalid path: {0}")]
    InvalidPath(String),
    /// The file system failed for another reason.
    #[error("could not read {}: {source}", .path.display())]
    Io {
        /// Path that failed.
        path: PathBuf,
        /// Underlying file system error.
        #[source]
        source: io::Error,
    },
}

impl From<LocateGameError> for OpenGameError {
    fn from(error: LocateGameError) -> Self {
        match error {
            LocateGameError::Utf16(path) => Self::Utf16(path),
            LocateGameError::GameOutOfRange { index, count } => {
                Self::GameOutOfRange { index, count }
            }
        }
    }
}
