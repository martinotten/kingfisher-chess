//! Moving files with sidecars and folders to the system trash.

use std::fs;
use std::path::PathBuf;

use kingfisher_app::browse_files::{BrowseError, EntryPath};

use super::DiskShelf;
use super::resolve_entry::{
    clear_cache, resolve_entry, sidecar_absolute, sidecar_path, sidecar_present,
};

/// Adds the sidecar to the file's trash targets when it exists.
pub(super) fn delete(shelf: &DiskShelf, path: &EntryPath) -> Result<(), BrowseError> {
    let (absolute, metadata) = resolve_entry(shelf, path)?;
    let mut targets = vec![(path.clone(), absolute.clone())];
    if metadata.is_file() {
        let info_abs = sidecar_absolute(&absolute);
        if sidecar_present(&info_abs)? {
            targets.push((sidecar_path(path)?, info_abs));
        }
    } else if !metadata.is_dir() {
        return Err(BrowseError::NotRegularFile);
    }
    let paths: Vec<PathBuf> = targets.iter().map(|(_, target)| target.clone()).collect();
    if shelf.trash.send(&paths).is_ok() {
        clear_cache(shelf, &absolute);
        return Ok(());
    }
    let kept: Vec<EntryPath> = targets
        .into_iter()
        .filter(|(_, target)| fs::symlink_metadata(target).is_ok())
        .map(|(relative, _)| relative)
        .collect();
    if kept.is_empty() {
        clear_cache(shelf, &absolute);
        Ok(())
    } else if kept.len() == paths.len() {
        Err(BrowseError::TrashFailed)
    } else {
        Err(BrowseError::Partial { kept })
    }
}
