//! Failures while locating or reading a game inside a PGN file.

use std::path::PathBuf;

/// Why a game inside a file could not be located or decoded.
#[derive(Debug, thiserror::Error)]
pub enum LocateGameError {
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
}
