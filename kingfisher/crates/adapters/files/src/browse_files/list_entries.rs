//! Recursive listing with lazy, stamp-keyed game counts.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use crate::write_atomically::read_with_stamp;
use kingfisher_app::browse_files::{BrowseError, EntryPath, FileEntry, FileKind, sort_entries};

use super::DiskShelf;
use super::edit_info::read_sidecar;
use super::resolve_entry::{cached_count, child_path, ensure_root, map_io_error, store_count};

struct ListContext<'a> {
    shelf: &'a DiskShelf,
    count_games: fn(&str) -> usize,
}

struct ListedItem {
    name: String,
    path: PathBuf,
}

/// Lists the tree below the shelf root, skipping symbolic links.
pub(super) fn list(
    shelf: &DiskShelf,
    count_games: fn(&str) -> usize,
) -> Result<Vec<FileEntry>, BrowseError> {
    ensure_root(shelf)?;
    let context = ListContext { shelf, count_games };
    let mut entries = list_folder(&context, &shelf.root, &EntryPath::root())?;
    sort_entries(&mut entries);
    Ok(entries)
}

fn list_folder(
    context: &ListContext<'_>,
    dir: &Path,
    relative: &EntryPath,
) -> Result<Vec<FileEntry>, BrowseError> {
    let read_dir = fs::read_dir(dir).map_err(map_io_error)?;
    let mut entries = Vec::new();
    for item in read_dir {
        let item = item.map_err(map_io_error)?;
        let file_type = item.file_type().map_err(map_io_error)?;
        if file_type.is_symlink() {
            continue;
        }
        let Some(name) = item.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let path = item.path();
        if file_type.is_dir() {
            push_folder(context, relative, &ListedItem { name, path }, &mut entries)?;
        } else if file_type.is_file() && is_pgn(&path) {
            push_file(context, relative, &ListedItem { name, path }, &mut entries)?;
        }
    }
    Ok(entries)
}

fn push_folder(
    context: &ListContext<'_>,
    parent: &EntryPath,
    item: &ListedItem,
    entries: &mut Vec<FileEntry>,
) -> Result<(), BrowseError> {
    let relative = child_path(parent, &item.name)?;
    let children = list_folder(context, &item.path, &relative)?;
    entries.push(FileEntry {
        path: relative,
        name: item.name.clone(),
        kind: FileKind::Folder,
        tags: Vec::new(),
        game_count: 0,
        children,
    });
    Ok(())
}

fn push_file(
    context: &ListContext<'_>,
    parent: &EntryPath,
    item: &ListedItem,
    entries: &mut Vec<FileEntry>,
) -> Result<(), BrowseError> {
    let stem = Path::new(&item.name)
        .file_stem()
        .and_then(OsStr::to_str)
        .unwrap_or(item.name.as_str())
        .to_owned();
    let relative = child_path(parent, &item.name)?;
    let (kind, tags) = read_sidecar(&item.path);
    let game_count = count_games_at(context.shelf, &item.path, context.count_games);
    entries.push(FileEntry {
        path: relative,
        name: stem,
        kind,
        tags,
        game_count,
        children: Vec::new(),
    });
    Ok(())
}

fn is_pgn(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pgn"))
}

pub(super) fn count_games_at(
    shelf: &DiskShelf,
    path: &Path,
    count_games: fn(&str) -> usize,
) -> usize {
    let Ok((bytes, stamp)) = read_with_stamp(path) else {
        return 0;
    };
    if let Some(count) = cached_count(shelf, path, &stamp) {
        return count;
    }
    let text = String::from_utf8_lossy(&bytes);
    let count = count_games(&text);
    store_count(shelf, path, stamp, count);
    count
}
