//! Creating PGN files, folders and copies without overwriting.

use std::fs;
use std::path::Path;

use crate::write_atomically::{Expected, WriteError, write_atomically};
use kingfisher_app::browse_files::{
    BrowseError, EntryPath, NewFile, NewFolder, file_stem, normalize_contents, validate_file_kind,
    validate_name,
};

use super::DiskShelf;
use super::edit_info::encode_new;
use super::resolve_entry::{
    child_path, clear_cache, map_io_error, map_write_error, parent_path, resolve_entry,
    resolve_folder, sidecar_absolute, sidecar_present,
};
use super::send_trash::{is_symlink, path_exists};

/// Creates a PGN file and its sidecar, rolling the PGN back when the sidecar fails.
pub(super) fn create_file(shelf: &DiskShelf, request: &NewFile) -> Result<EntryPath, BrowseError> {
    validate_file_kind(request.kind)?;
    let stem = file_stem(&request.name)?;
    let parent_abs = resolve_folder(shelf, &request.parent)?;
    let pgn_name = format!("{stem}.pgn");
    let info_name = format!("{stem}.info");
    let pgn_abs = parent_abs.join(&pgn_name);
    let info_abs = parent_abs.join(&info_name);
    if is_symlink(&pgn_abs) || is_symlink(&info_abs) {
        return Err(BrowseError::AlreadyExists);
    }
    let pgn_rel = child_path(&request.parent, &pgn_name)?;
    let contents = normalize_contents(request.contents.as_deref());
    let info_bytes = encode_new(request.kind)?;
    write_atomically(&pgn_abs, contents.as_bytes(), Expected::Missing).map_err(map_write_error)?;
    if let Err(error) = write_atomically(&info_abs, &info_bytes, Expected::Missing) {
        return Err(rollback_created(&pgn_abs, pgn_rel, map_write_error(error)));
    }
    Ok(pgn_rel)
}

/// Creates one folder below an existing folder.
pub(super) fn create_folder(
    shelf: &DiskShelf,
    request: &NewFolder,
) -> Result<EntryPath, BrowseError> {
    let name = validate_name(&request.name)?;
    let parent_abs = resolve_folder(shelf, &request.parent)?;
    let absolute = parent_abs.join(&name);
    if path_exists(&absolute) {
        return Err(BrowseError::AlreadyExists);
    }
    fs::create_dir(&absolute).map_err(map_io_error)?;
    child_path(&request.parent, &name)
}

struct DuplicateSource<'a> {
    bytes: &'a [u8],
    info: Option<&'a [u8]>,
    stem: &'a str,
    parent_rel: &'a EntryPath,
    parent_abs: &'a Path,
}

/// Copies a PGN file and its sidecar to the first free copy name.
pub(super) fn duplicate(shelf: &DiskShelf, path: &EntryPath) -> Result<EntryPath, BrowseError> {
    let (source_abs, metadata) = resolve_entry(shelf, path)?;
    if !metadata.is_file() {
        return Err(BrowseError::NotRegularFile);
    }
    let bytes = fs::read(&source_abs).map_err(map_io_error)?;
    let sidecar = sidecar_absolute(&source_abs);
    let info_bytes = if sidecar_present(&sidecar)? {
        Some(fs::read(&sidecar).map_err(map_io_error)?)
    } else {
        None
    };
    let stem = source_abs
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or(BrowseError::InvalidName)?
        .to_owned();
    let parent_rel = parent_path(path)?;
    let parent_abs = source_abs.parent().ok_or(BrowseError::Io)?;
    let source = DuplicateSource {
        bytes: &bytes,
        info: info_bytes.as_deref(),
        stem: &stem,
        parent_rel: &parent_rel,
        parent_abs,
    };
    duplicate_attempts(shelf, &source)
}

fn duplicate_attempts(
    shelf: &DiskShelf,
    source: &DuplicateSource<'_>,
) -> Result<EntryPath, BrowseError> {
    for attempt in 1..1000 {
        let name = copy_name(source.stem, attempt);
        let pgn_name = format!("{name}.pgn");
        let info_name = format!("{name}.info");
        let pgn_abs = source.parent_abs.join(&pgn_name);
        let info_abs = source.parent_abs.join(&info_name);
        if is_symlink(&pgn_abs) || is_symlink(&info_abs) {
            continue;
        }
        if source.info.is_none() && path_exists(&info_abs) {
            continue;
        }
        let pgn_rel = child_path(source.parent_rel, &pgn_name)?;
        if !write_new(&pgn_abs, source.bytes)? {
            continue;
        }
        if let Some(info) = source.info
            && let CopyOutcome::Retry = write_copy_info(&pgn_abs, &info_abs, info, &pgn_rel)?
        {
            continue;
        }
        clear_cache(shelf, &pgn_abs);
        return Ok(pgn_rel);
    }
    Err(BrowseError::AlreadyExists)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum CopyOutcome {
    Done,
    Retry,
}

fn copy_name(stem: &str, attempt: usize) -> String {
    if attempt == 1 {
        format!("{stem} copy")
    } else {
        format!("{stem} copy {attempt}")
    }
}

pub(super) fn write_new(path: &Path, bytes: &[u8]) -> Result<bool, BrowseError> {
    match write_atomically(path, bytes, Expected::Missing) {
        Ok(_) => Ok(true),
        Err(WriteError::AlreadyExists | WriteError::ChangedElsewhere) => Ok(false),
        Err(error) => Err(map_write_error(error)),
    }
}

pub(super) fn write_copy_info(
    pgn_abs: &Path,
    info_abs: &Path,
    bytes: &[u8],
    pgn_rel: &EntryPath,
) -> Result<CopyOutcome, BrowseError> {
    match write_atomically(info_abs, bytes, Expected::Missing) {
        Ok(_) => Ok(CopyOutcome::Done),
        Err(WriteError::AlreadyExists | WriteError::ChangedElsewhere) => {
            remove_created(pgn_abs, pgn_rel)?;
            Ok(CopyOutcome::Retry)
        }
        Err(error) => {
            let mapped = map_write_error(error);
            remove_created(pgn_abs, pgn_rel)?;
            Err(mapped)
        }
    }
}

pub(super) fn rollback_created(
    pgn_abs: &Path,
    pgn_rel: EntryPath,
    error: BrowseError,
) -> BrowseError {
    if fs::remove_file(pgn_abs).is_ok() {
        error
    } else {
        BrowseError::Partial {
            kept: vec![pgn_rel],
        }
    }
}

pub(super) fn remove_created(pgn_abs: &Path, pgn_rel: &EntryPath) -> Result<(), BrowseError> {
    match fs::remove_file(pgn_abs) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(BrowseError::Partial {
            kept: vec![pgn_rel.clone()],
        }),
    }
}
