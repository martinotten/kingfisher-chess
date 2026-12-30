//! Reads PGN files from disk for the open-game flow.

use std::fs;
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use kingfisher_app::open_game::{FileBytes, FileStamp, GameFileReader, OpenGameError};

use crate::write_atomically::read_with_stamp;

/// Largest PGN file the reader accepts: 2 GiB.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The file system implementation of the open-game port.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileGameReader;

impl GameFileReader for FileGameReader {
    fn read_file(&self, path: &Path) -> Result<FileBytes, OpenGameError> {
        let canonical = fs::canonicalize(path).map_err(|error| map_error(path, error))?;
        let metadata = fs::metadata(&canonical).map_err(|error| map_error(path, error))?;
        if metadata.is_dir() {
            return Err(OpenGameError::IsDirectory(path.to_path_buf()));
        }
        if !metadata.is_file() {
            return Err(OpenGameError::NotAFile(path.to_path_buf()));
        }
        if metadata.len() > MAX_FILE_BYTES {
            return Err(OpenGameError::TooLarge {
                path: path.to_path_buf(),
                size: metadata.len(),
            });
        }
        let (bytes, stamp) = read_with_stamp(&canonical).map_err(|error| map_error(path, error))?;
        Ok(FileBytes {
            path: canonical,
            bytes,
            stamp: FileStamp::new(
                stamp.len,
                stamp.modified.and_then(system_time_nanos),
                stamp.sha256,
            ),
        })
    }

    fn is_file(&self, path: &Path) -> bool {
        fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
    }
}

fn system_time_nanos(time: SystemTime) -> Option<u64> {
    let duration = time.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(duration.as_nanos()).ok()
}

fn map_error(path: &Path, error: io::Error) -> OpenGameError {
    match error.kind() {
        io::ErrorKind::NotFound => OpenGameError::NotFound(path.to_path_buf()),
        io::ErrorKind::PermissionDenied => OpenGameError::PermissionDenied(path.to_path_buf()),
        _ => OpenGameError::Io {
            path: path.to_path_buf(),
            source: error,
        },
    }
}

#[cfg(test)]
mod tests;
