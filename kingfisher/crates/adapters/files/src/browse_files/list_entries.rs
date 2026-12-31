//! Metadata-only directory listing with hidden, link and error handling.

use std::fs::{self, DirEntry, Metadata, ReadDir};
use std::path::Path;

use kingfisher_app::browse_files::{
    BrowseError, EntryPath, EntryStatus, FileEntry, FileKind, ModifiedTime,
};

use super::edit_info::read_sidecar;
use super::resolve_entry::{cached_count, child_path, ensure_root, map_io_error};
use super::{CountStamp, DiskShelf};

pub(super) enum FolderListing {
    Children(Vec<FileEntry>),
    Unreadable,
    Missing,
}

/// Lists entries below the root without opening any PGN file.
pub(super) fn list(shelf: &DiskShelf) -> Result<Vec<FileEntry>, BrowseError> {
    ensure_root(shelf)?;
    let read_dir = fs::read_dir(&shelf.root).map_err(map_io_error)?;
    Ok(list_read_dir(shelf, read_dir, &EntryPath::root()))
}

fn list_read_dir(shelf: &DiskShelf, read_dir: ReadDir, parent: &EntryPath) -> Vec<FileEntry> {
    let mut entries = Vec::new();
    for item in read_dir.flatten() {
        if let Some(entry) = listed_entry(shelf, &item, parent) {
            entries.push(entry);
        }
    }
    entries
}

fn listed_entry(shelf: &DiskShelf, item: &DirEntry, parent: &EntryPath) -> Option<FileEntry> {
    let name = item.file_name().to_str().map(str::to_owned)?;
    if name.starts_with('.') {
        return None;
    }
    let file_type = item.file_type().ok()?;
    let path = item.path();
    if file_type.is_symlink() {
        let target = fs::metadata(&path).ok()?;
        if target.is_file() && is_pgn(&path) {
            return listed_file(shelf, parent, &name, &path);
        }
        return None;
    }
    if file_type.is_dir() {
        return listed_folder(shelf, parent, name, &path);
    }
    if file_type.is_file() {
        return is_pgn(&path)
            .then(|| listed_file(shelf, parent, &name, &path))
            .flatten();
    }
    None
}

pub(super) fn listed_folder(
    shelf: &DiskShelf,
    parent: &EntryPath,
    name: String,
    path: &Path,
) -> Option<FileEntry> {
    let relative = child_path(parent, &name).ok()?;
    let (children, status) = match folder_listing(shelf, path, &relative) {
        FolderListing::Missing => return None,
        FolderListing::Unreadable => (Vec::new(), EntryStatus::Unreadable),
        FolderListing::Children(children) => (children, EntryStatus::Readable),
    };
    Some(FileEntry {
        path: relative,
        name,
        kind: FileKind::Folder,
        tags: Vec::new(),
        game_count: None,
        status,
        modified: fs::metadata(path).ok().as_ref().and_then(change_date),
        children,
    })
}

fn folder_listing(shelf: &DiskShelf, path: &Path, relative: &EntryPath) -> FolderListing {
    match fs::read_dir(path) {
        Ok(read_dir) => FolderListing::Children(list_read_dir(shelf, read_dir, relative)),
        Err(error) => classify_read_error(error.kind()),
    }
}

pub(super) fn classify_read_error(kind: std::io::ErrorKind) -> FolderListing {
    if kind == std::io::ErrorKind::NotFound {
        FolderListing::Missing
    } else {
        FolderListing::Unreadable
    }
}

fn listed_file(
    shelf: &DiskShelf,
    parent: &EntryPath,
    name: &str,
    path: &Path,
) -> Option<FileEntry> {
    let stem = Path::new(name).file_stem()?.to_str()?.to_owned();
    let relative = child_path(parent, name).ok()?;
    let (kind, tags) = read_sidecar(path);
    let metadata = fs::metadata(path).ok();
    let stamp = metadata.as_ref().map(CountStamp::of);
    Some(FileEntry {
        path: relative,
        name: stem,
        kind,
        tags,
        game_count: stamp.and_then(|stamp| cached_count(shelf, path, stamp)),
        status: EntryStatus::Readable,
        modified: metadata.as_ref().and_then(change_date),
        children: Vec::new(),
    })
}

fn change_date(metadata: &Metadata) -> Option<ModifiedTime> {
    ModifiedTime::from_system_time(metadata.modified().ok()?)
}

fn is_pgn(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pgn"))
}
