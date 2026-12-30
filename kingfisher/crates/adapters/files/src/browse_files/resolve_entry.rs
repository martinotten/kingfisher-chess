//! Root-safe path resolution and small filesystem helpers.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::write_atomically::WriteError;
use kingfisher_app::browse_files::{BrowseError, EntryPath, destination_conflicts};

use super::{CachedCount, CountStamp, DiskShelf};

/// Creates the root when missing and follows a root symbolic link.
pub(super) fn prepare_root(root: &Path) -> Result<PathBuf, BrowseError> {
    match fs::metadata(root) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Err(BrowseError::NotRegularFile),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if fs::symlink_metadata(root).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
                return Err(BrowseError::NotRegularFile);
            }
            fs::create_dir_all(root).map_err(map_io_error)?;
        }
        Err(error) => return Err(map_io_error(error)),
    }
    fs::canonicalize(root).map_err(map_io_error)
}

/// Ensures the stored root still exists and is a real folder.
pub(super) fn ensure_root(shelf: &DiskShelf) -> Result<(), BrowseError> {
    match fs::symlink_metadata(&shelf.root) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_dir() => {
            Err(BrowseError::NotRegularFile)
        }
        Ok(_) => Ok(()),
        Err(_) => fs::create_dir_all(&shelf.root).map_err(map_io_error),
    }
}

/// Resolves a relative folder path without following any symbolic link.
pub(super) fn resolve_folder(shelf: &DiskShelf, path: &EntryPath) -> Result<PathBuf, BrowseError> {
    ensure_root(shelf)?;
    let mut current = shelf.root.clone();
    for part in path.as_path().iter() {
        current.push(part);
        let metadata = fs::symlink_metadata(&current).map_err(map_io_error)?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(BrowseError::NotRegularFile);
        }
    }
    Ok(current)
}

/// Resolves an existing entry and rejects root, links and missing parents.
pub(super) fn locate_entry(
    shelf: &DiskShelf,
    path: &EntryPath,
) -> Result<(PathBuf, fs::Metadata), BrowseError> {
    if path.is_root() {
        return Err(BrowseError::NotFound);
    }
    let parent = parent_path(path)?;
    let parent_abs = resolve_folder(shelf, &parent)?;
    let name = path.name().ok_or(BrowseError::NotFound)?;
    let absolute = parent_abs.join(name);
    let metadata = fs::symlink_metadata(&absolute).map_err(map_io_error)?;
    if metadata.file_type().is_symlink() {
        return Err(BrowseError::NotRegularFile);
    }
    Ok((absolute, metadata))
}

/// Resolves a PGN file, following a symbolic link like atomic writes do.
pub(super) fn locate_file(
    shelf: &DiskShelf,
    path: &EntryPath,
) -> Result<(PathBuf, fs::Metadata), BrowseError> {
    if path.is_root() {
        return Err(BrowseError::NotFound);
    }
    let parent = parent_path(path)?;
    let parent_abs = resolve_folder(shelf, &parent)?;
    let name = path.name().ok_or(BrowseError::NotFound)?;
    let absolute = parent_abs.join(name);
    let metadata = fs::metadata(&absolute).map_err(map_io_error)?;
    if !metadata.is_file() {
        return Err(BrowseError::NotRegularFile);
    }
    Ok((absolute, metadata))
}

/// The relative parent folder of an entry path.
pub(super) fn parent_path(path: &EntryPath) -> Result<EntryPath, BrowseError> {
    let parent = path
        .as_path()
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf);
    EntryPath::from_path(parent)
}

/// Builds a child path below a parent without re-validating existing names.
pub(super) fn child_path(parent: &EntryPath, name: &str) -> Result<EntryPath, BrowseError> {
    EntryPath::from_path(parent.as_path().join(name))
}

/// Replaces the `.pgn` suffix with `.info` for the sidecar path.
pub(super) fn sidecar_path(path: &EntryPath) -> Result<EntryPath, BrowseError> {
    EntryPath::from_path(path.as_path().with_extension("info"))
}

/// The absolute sidecar path beside a PGN file.
pub(super) fn sidecar_absolute(pgn: &Path) -> PathBuf {
    pgn.with_extension("info")
}

/// Reports whether a sidecar exists and is a regular file, following links.
pub(super) fn sidecar_present(sidecar: &Path) -> Result<bool, BrowseError> {
    match fs::metadata(sidecar) {
        Ok(metadata) if !metadata.is_file() => Err(BrowseError::NotRegularFile),
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(map_io_error(error)),
    }
}

/// Whether a file exists as a destination, including dangling links.
pub(super) fn path_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Whether a move target is occupied by a different file.
pub(super) fn destination_blocked(source: &Path, destination: &Path) -> bool {
    let exists = path_exists(destination);
    let same = exists && same_file::is_same_file(source, destination).unwrap_or(false);
    destination_conflicts(exists, same)
}

/// Moves a file to a target unless a different existing file blocks it.
pub(super) fn rename_no_clobber(from: &Path, to: &Path) -> Result<(), BrowseError> {
    if destination_blocked(from, to) {
        return Err(BrowseError::AlreadyExists);
    }
    fs::rename(from, to).map_err(map_io_error)
}

/// Forgets the cached game count for one absolute PGN path.
pub(super) fn clear_cache(shelf: &DiskShelf, pgn: &Path) {
    let mut counts = shelf.counts.lock().unwrap_or_else(recover_poison);
    counts.remove(pgn);
}

/// Inserts a game count keyed by size and modification time.
pub(super) fn store_count(shelf: &DiskShelf, pgn: &Path, stamp: CountStamp, count: u64) {
    let mut counts = shelf.counts.lock().unwrap_or_else(recover_poison);
    counts.insert(pgn.to_path_buf(), CachedCount { stamp, count });
}

/// Reads a cached count when size and modification time still match.
pub(super) fn cached_count(shelf: &DiskShelf, pgn: &Path, stamp: CountStamp) -> Option<u64> {
    let counts = shelf.counts.lock().unwrap_or_else(recover_poison);
    counts
        .get(pgn)
        .filter(|cached| cached.stamp == stamp)
        .map(|cached| cached.count)
}

fn recover_poison<T>(poisoned: std::sync::PoisonError<T>) -> T {
    poisoned.into_inner()
}

/// Maps filesystem errors while keeping expected causes distinct.
pub(super) fn map_io_error(error: io::Error) -> BrowseError {
    let kind = error.kind();
    drop(error);
    match kind {
        io::ErrorKind::AlreadyExists => BrowseError::AlreadyExists,
        io::ErrorKind::NotFound => BrowseError::NotFound,
        io::ErrorKind::PermissionDenied => BrowseError::PermissionDenied,
        io::ErrorKind::StorageFull => BrowseError::NoSpace,
        other => BrowseError::Io(other),
    }
}

/// Maps atomic-write errors into the flow error type.
pub(super) fn map_write_error(error: WriteError) -> BrowseError {
    match error {
        WriteError::ChangedElsewhere => BrowseError::ChangedElsewhere,
        WriteError::AlreadyExists => BrowseError::AlreadyExists,
        WriteError::ReadOnly => BrowseError::ReadOnly,
        WriteError::Io(error) => map_io_error(error),
    }
}
