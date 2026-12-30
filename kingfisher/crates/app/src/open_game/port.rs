//! The blocking file port used by opening and by the recent file list.

use std::path::{Path, PathBuf};

use crate::locate_game::FileStamp;

use super::error::OpenGameError;

/// Bytes of a PGN file together with its resolved path and stamp.
#[derive(Clone, Debug)]
pub struct FileBytes {
    /// Canonical path of the opened file.
    pub path: PathBuf,
    /// Raw file bytes.
    pub bytes: Vec<u8>,
    /// Identity of those bytes at the time they were read.
    pub stamp: FileStamp,
}

/// Reads PGN files and reports whether a recently used file still exists.
pub trait GameFileReader: Send + Sync {
    /// Reads the complete bytes of the regular file at `path`.
    ///
    /// # Errors
    ///
    /// Returns typed errors for missing, unreadable, non-regular and oversized
    /// files.
    fn read_file(&self, path: &Path) -> Result<FileBytes, OpenGameError>;

    /// Whether `path` currently names a regular file.
    fn is_file(&self, path: &Path) -> bool;
}
