//! Stores the session file atomically in the profile folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use kingfisher_app::locate_game::FileStamp;
use kingfisher_app::restore_session::{
    FileMeta, QuarantineReason, RestoreSessionError, SessionFilePort,
};

use crate::write_atomically::{Expected, read_with_stamp, write_atomically};

/// Name of the session file inside the profile folder.
pub const FILE_NAME: &str = "tabs.json";

/// The file system implementation of the session port.
pub struct FileSessionPort {
    path: PathBuf,
    backup_counter: std::sync::atomic::AtomicU64,
}

impl FileSessionPort {
    /// Creates a port for `<profile_dir>/tabs.json`.
    pub fn new(profile_dir: &Path) -> Self {
        Self {
            path: profile_dir.join(FILE_NAME),
            backup_counter: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// The session file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn next_backup_path(&self, reason: QuarantineReason) -> PathBuf {
        let parent = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let suffix = match reason {
            QuarantineReason::Unreadable => "unreadable".to_owned(),
            QuarantineReason::NewerVersion { version } => format!("newer-v{version}"),
        };
        loop {
            let count = self
                .backup_counter
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let candidate =
                parent.join(format!("{FILE_NAME}.{suffix}-{}", count.saturating_add(1)));
            if fs::symlink_metadata(&candidate).is_err() {
                return candidate;
            }
        }
    }
}

impl SessionFilePort for FileSessionPort {
    fn read_session(&self) -> Result<Option<Vec<u8>>, RestoreSessionError> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(session_io(&self.path, source)),
        }
    }

    fn quarantine_session(&self, reason: QuarantineReason) -> Result<PathBuf, RestoreSessionError> {
        let backup = self.next_backup_path(reason);
        match fs::rename(&self.path, &backup) {
            Ok(()) => Ok(backup),
            Err(source) => Err(RestoreSessionError::Backup {
                path: self.path.clone(),
                source,
            }),
        }
    }

    fn write_session(&self, bytes: &[u8]) -> Result<(), RestoreSessionError> {
        write_atomically(&self.path, bytes, Expected::Any)
            .map(|_| ())
            .map_err(|error| match error {
                crate::write_atomically::WriteError::Io(source) => session_io(&self.path, source),
                other => session_io(&self.path, io::Error::other(other.to_string())),
            })
    }

    fn file_meta(&self, path: &Path) -> Result<Option<FileMeta>, RestoreSessionError> {
        match fs::metadata(path) {
            Ok(metadata) if metadata.is_dir() => Err(session_io(
                path,
                io::Error::new(io::ErrorKind::InvalidInput, "path is a directory"),
            )),
            Ok(metadata) => Ok(Some(FileMeta {
                len: metadata.len(),
                modified_nanos: metadata.modified().ok().and_then(system_time_nanos),
            })),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(session_io(path, source)),
        }
    }

    fn file_stamp(&self, path: &Path) -> Result<Option<FileStamp>, RestoreSessionError> {
        match fs::metadata(path) {
            Ok(metadata) if metadata.is_dir() => {
                return Err(session_io(
                    path,
                    io::Error::new(io::ErrorKind::InvalidInput, "path is a directory"),
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(session_io(path, source)),
        }
        read_with_stamp(path)
            .map(|(_, stamp)| Some(stamp))
            .map_err(|source| session_io(path, source))
    }
}

fn session_io(path: &Path, source: io::Error) -> RestoreSessionError {
    RestoreSessionError::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests;

fn system_time_nanos(time: SystemTime) -> Option<u64> {
    let duration = time.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(duration.as_nanos()).ok()
}
