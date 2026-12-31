//! Reads PGN files from disk for the open-game flow.

use std::fs;
use std::io;
use std::path::Path;

use kingfisher_app::locate_game::clean_canonical_path;
use kingfisher_app::open_game::{FileBytes, GameFileReader, OpenGameError};

use crate::write_atomically::read_with_stamp;

/// Largest PGN file the reader accepts: 2 GiB.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The file system implementation of the open-game port.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileGameReader;

impl GameFileReader for FileGameReader {
    fn read_file(&self, path: &Path) -> Result<FileBytes, OpenGameError> {
        let canonical = fs::canonicalize(path).map_err(|error| map_error(path, error))?;
        let metadata = fs::metadata(&canonical).ok();
        if metadata.as_ref().is_some_and(|meta| meta.is_dir()) {
            return Err(OpenGameError::IsDirectory(path.to_path_buf()));
        }
        if metadata.as_ref().is_some_and(|meta| !meta.is_file()) {
            return Err(OpenGameError::NotAFile(path.to_path_buf()));
        }
        let size = metadata.as_ref().map_or(0, |meta| meta.len());
        check_size(path, size)?;
        let (bytes, stamp) = read_with_stamp(&canonical).map_err(|error| map_error(path, error))?;
        Ok(FileBytes {
            path: clean_canonical_path(&canonical, cfg!(windows)),
            bytes,
            stamp,
        })
    }

    fn is_file(&self, path: &Path) -> bool {
        fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
    }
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

fn check_size(path: &Path, size: u64) -> Result<(), OpenGameError> {
    if size > MAX_FILE_BYTES {
        return Err(OpenGameError::TooLarge {
            path: path.to_path_buf(),
            size,
        });
    }
    Ok(())
}
