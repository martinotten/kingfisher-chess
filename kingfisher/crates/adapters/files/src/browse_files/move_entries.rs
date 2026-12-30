//! Renaming and moving files with sidecars, and folders.

use std::fs;
use std::path::PathBuf;

use kingfisher_app::browse_files::{BrowseError, EntryPath, MoveEntry, RenameEntry};

use super::DiskShelf;
use super::resolve_entry::{
    child_path, clear_cache, destination_blocked, locate_entry, map_io_error, parent_path,
    rename_no_clobber, resolve_folder, sidecar_absolute, sidecar_path, sidecar_present,
};

/// Renames a file with its sidecar or a folder without replacing anything else.
pub(super) fn rename(shelf: &DiskShelf, request: &RenameEntry) -> Result<EntryPath, BrowseError> {
    let (source_abs, metadata) = locate_entry(shelf, request.path())?;
    let parent_rel = parent_path(request.path())?;
    let parent_abs = source_abs
        .parent()
        .ok_or(BrowseError::Io(std::io::ErrorKind::Other))?
        .to_path_buf();
    if metadata.is_dir() {
        let rename = FolderRename {
            source_rel: request.path(),
            new_name: request.new_name().as_str(),
            parent_rel: &parent_rel,
            parent_abs: &parent_abs,
            source_abs: &source_abs,
        };
        return rename_folder(shelf, &rename);
    }
    if !metadata.is_file() {
        return Err(BrowseError::NotRegularFile);
    }
    let name = format!("{}.pgn", request.new_name().as_str());
    let dest_rel = child_path(&parent_rel, &name)?;
    if dest_rel == *request.path() {
        return Ok(dest_rel);
    }
    let source = FileLocations::new(request.path(), source_abs)?;
    let dest = FileLocations::new(&dest_rel, parent_abs.join(&name))?;
    relocate_file(shelf, &source, &dest)?;
    Ok(dest_rel)
}

struct FolderRename<'a> {
    source_rel: &'a EntryPath,
    new_name: &'a str,
    parent_rel: &'a EntryPath,
    parent_abs: &'a std::path::Path,
    source_abs: &'a std::path::Path,
}

fn rename_folder(shelf: &DiskShelf, rename: &FolderRename<'_>) -> Result<EntryPath, BrowseError> {
    let dest_rel = child_path(rename.parent_rel, rename.new_name)?;
    if dest_rel == *rename.source_rel {
        return Ok(dest_rel);
    }
    let source_abs = resolve_folder(shelf, rename.source_rel)?;
    let dest_abs = rename.parent_abs.join(rename.new_name);
    if destination_blocked(rename.source_abs, &dest_abs) {
        return Err(BrowseError::AlreadyExists);
    }
    fs::rename(&source_abs, &dest_abs).map_err(map_io_error)?;
    Ok(dest_rel)
}

/// Moves a file with its sidecar or a folder into another folder.
pub(super) fn move_entry(shelf: &DiskShelf, request: &MoveEntry) -> Result<EntryPath, BrowseError> {
    let (source_abs, metadata) = locate_entry(shelf, request.path())?;
    let target_abs = resolve_folder(shelf, request.target_folder())?;
    let parent_rel = parent_path(request.path())?;
    if parent_rel == *request.target_folder() {
        return Ok(request.path().clone());
    }
    let name = request.path().name().ok_or(BrowseError::NotFound)?;
    let dest_rel = child_path(request.target_folder(), name)?;
    let dest_abs = target_abs.join(name);
    if metadata.is_dir() {
        if request.target_folder().starts_with(request.path()) {
            return Err(BrowseError::InvalidMove);
        }
        if destination_blocked(&source_abs, &dest_abs) {
            return Err(BrowseError::AlreadyExists);
        }
        fs::rename(&source_abs, &dest_abs).map_err(map_io_error)?;
        return Ok(dest_rel);
    }
    if !metadata.is_file() {
        return Err(BrowseError::NotRegularFile);
    }
    let source = FileLocations::new(request.path(), source_abs)?;
    let dest = FileLocations::new(&dest_rel, dest_abs)?;
    relocate_file(shelf, &source, &dest)?;
    Ok(dest_rel)
}

pub(super) struct FileLocations {
    pgn_rel: EntryPath,
    pgn_abs: PathBuf,
    info_rel: EntryPath,
    info_abs: PathBuf,
}

impl FileLocations {
    pub(super) fn new(pgn_rel: &EntryPath, pgn_abs: PathBuf) -> Result<Self, BrowseError> {
        Ok(Self {
            info_rel: sidecar_path(pgn_rel)?,
            info_abs: sidecar_absolute(&pgn_abs),
            pgn_rel: pgn_rel.clone(),
            pgn_abs,
        })
    }
}

fn relocate_file(
    shelf: &DiskShelf,
    source: &FileLocations,
    dest: &FileLocations,
) -> Result<(), BrowseError> {
    if destination_blocked(&source.pgn_abs, &dest.pgn_abs)
        || destination_blocked(&source.info_abs, &dest.info_abs)
    {
        return Err(BrowseError::AlreadyExists);
    }
    let has_info = sidecar_present(&source.info_abs)?;
    rename_no_clobber(&source.pgn_abs, &dest.pgn_abs)?;
    if has_info && let Err(error) = rename_no_clobber(&source.info_abs, &dest.info_abs) {
        return Err(rollback_relocation(source, dest, error));
    }
    clear_cache(shelf, &source.pgn_abs);
    clear_cache(shelf, &dest.pgn_abs);
    Ok(())
}

pub(super) fn rollback_relocation(
    source: &FileLocations,
    dest: &FileLocations,
    error: BrowseError,
) -> BrowseError {
    if rename_no_clobber(&dest.pgn_abs, &source.pgn_abs).is_ok() {
        return error;
    }
    BrowseError::Partial {
        kept: vec![dest.pgn_rel.clone(), source.info_rel.clone()],
    }
}
