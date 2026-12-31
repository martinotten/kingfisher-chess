//! Checks a file before DuckDB may touch it.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use super::error::OpenError;

/// The DuckDB file header stores its magic bytes after one block header word.
const MAGIC_OFFSET: usize = 8;
const MAGIC: &[u8; 4] = b"DUCK";
const PROBE_LEN: usize = MAGIC_OFFSET + 4;

/// A stable identity of the file on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileIdentity {
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(windows)]
    volume: Option<u32>,
    #[cfg(windows)]
    index: Option<u64>,
    #[cfg(not(any(unix, windows)))]
    len: u64,
}

/// Validates `path` and returns its canonical path.
pub(crate) fn preflight(path: &Path) -> Result<(PathBuf, FileIdentity), OpenError> {
    let metadata = fs::metadata(path).map_err(|error| map_io(path, &error))?;
    if !metadata.is_file() {
        return Err(OpenError::NotAFile(path.to_path_buf()));
    }
    if metadata.len() == 0 {
        return Err(OpenError::EmptyFile(path.to_path_buf()));
    }
    check_magic(path)?;
    let canonical = fs::canonicalize(path).map_err(|error| map_io(path, &error))?;
    Ok((canonical, identity(&metadata)))
}

fn identity(metadata: &fs::Metadata) -> FileIdentity {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        FileIdentity {
            device: metadata.dev(),
            inode: metadata.ino(),
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        FileIdentity {
            volume: metadata.volume_serial_number(),
            index: metadata.file_index(),
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        FileIdentity {
            len: metadata.len(),
        }
    }
}

fn check_magic(path: &Path) -> Result<(), OpenError> {
    let mut header = [0_u8; PROBE_LEN];
    match File::open(path).and_then(|mut file| file.read_exact(&mut header)) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
            return Err(OpenError::NotADatabase(path.to_path_buf()));
        }
        Err(error) => return Err(map_io(path, &error)),
    }
    if header.get(MAGIC_OFFSET..PROBE_LEN) == Some(MAGIC) {
        Ok(())
    } else {
        Err(OpenError::NotADatabase(path.to_path_buf()))
    }
}

/// Maps an input/output failure to the user-visible database error.
pub(crate) fn map_io(path: &Path, error: &io::Error) -> OpenError {
    let kind = error.kind();
    let raw = error.raw_os_error();
    if kind == io::ErrorKind::NotFound {
        return OpenError::NotFound(path.to_path_buf());
    }
    if is_disk_full(kind, raw) {
        return OpenError::DiskFull(path.to_path_buf());
    }
    if is_permission(kind, raw) {
        return OpenError::ReadOnlyFolder(path.to_path_buf());
    }
    OpenError::Failed(path.to_path_buf(), error.to_string())
}

/// Whether an I/O error reports a full disk or quota.
pub(crate) fn is_disk_full(kind: io::ErrorKind, raw: Option<i32>) -> bool {
    kind == io::ErrorKind::StorageFull || matches!(raw, Some(28 | 122))
}

/// Whether an I/O error reports missing write permission or a read-only mount.
pub(crate) fn is_permission(kind: io::ErrorKind, raw: Option<i32>) -> bool {
    kind == io::ErrorKind::PermissionDenied
        || kind == io::ErrorKind::ReadOnlyFilesystem
        || matches!(raw, Some(13 | 30))
}

/// Classifies an error message returned by the DuckDB engine.
pub(crate) fn map_engine_error(path: &Path, message: &str) -> OpenError {
    let lowered = message.to_ascii_lowercase();
    if lowered.contains("could not set lock")
        || lowered.contains("cannot set lock")
        || lowered.contains("lock is held")
        || lowered.contains("conflicting lock")
        || lowered.contains("database is locked")
    {
        return OpenError::Locked(path.to_path_buf());
    }
    if lowered.contains("not a valid duckdb")
        || lowered.contains("could not read enough bytes")
        || lowered.contains("corrupt")
        || lowered.contains("checksum")
        || lowered.contains("failed to read block")
        || lowered.contains("could not read block")
    {
        return OpenError::NotADatabase(path.to_path_buf());
    }
    if lowered.contains("permission") || lowered.contains("read-only") {
        return OpenError::ReadOnlyFolder(path.to_path_buf());
    }
    if lowered.contains("no space") || lowered.contains("disk full") {
        return OpenError::DiskFull(path.to_path_buf());
    }
    OpenError::Failed(path.to_path_buf(), message.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_magic_maps_a_read_error_without_a_database_header() {
        let dir = tempfile::tempdir().unwrap();
        let result = check_magic(dir.path());
        assert!(matches!(result, Err(OpenError::Failed(_, _))));
    }
}
