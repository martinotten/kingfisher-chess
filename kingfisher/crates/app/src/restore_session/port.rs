//! The blocking file port used by session restore and persistence.

use std::path::{Path, PathBuf};

use crate::locate_game::FileStamp;

use super::error::RestoreSessionError;

/// Why a session file is moved aside to a free backup name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuarantineReason {
    /// The file could not be read as a session.
    Unreadable,
    /// The file was written by this newer version.
    NewerVersion {
        /// Version number found in the file.
        version: u64,
    },
}

/// Cheap metadata of a game file, compared before reading or hashing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileMeta {
    /// Length of the file in bytes.
    pub len: u64,
    /// Modification time as nanoseconds since the Unix epoch.
    pub modified_nanos: Option<u64>,
}

/// Reads, backs up and atomically writes the session file and checks game
/// files without parsing them.
pub trait SessionFilePort: Send + Sync {
    /// Reads the session file, or `None` when no session was stored yet.
    ///
    /// # Errors
    ///
    /// Returns [`RestoreSessionError::Io`] when the path cannot be read.
    fn read_session(&self) -> Result<Option<Vec<u8>>, RestoreSessionError>;

    /// Renames the session file to a free backup name that includes the
    /// reason, and returns the backup path. Never overwrites an earlier
    /// backup.
    ///
    /// # Errors
    ///
    /// Returns [`RestoreSessionError::Backup`] when the rename fails.
    fn quarantine_session(&self, reason: QuarantineReason) -> Result<PathBuf, RestoreSessionError>;

    /// Atomically replaces the session file with `bytes`.
    ///
    /// # Errors
    ///
    /// Returns [`RestoreSessionError::Io`] when the write fails.
    fn write_session(&self, bytes: &[u8]) -> Result<(), RestoreSessionError>;

    /// Returns cheap metadata without reading the file contents.
    ///
    /// # Errors
    ///
    /// Returns [`RestoreSessionError::Io`] when metadata cannot be read.
    fn file_meta(&self, path: &Path) -> Result<Option<FileMeta>, RestoreSessionError>;

    /// Returns the full stamp including the content hash of a game file, or
    /// `None` when it vanished.
    ///
    /// # Errors
    ///
    /// Returns [`RestoreSessionError::Io`] when the file cannot be read.
    fn file_stamp(&self, path: &Path) -> Result<Option<FileStamp>, RestoreSessionError>;
}
