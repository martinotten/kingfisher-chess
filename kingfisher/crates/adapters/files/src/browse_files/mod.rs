//! PGN folder tree on disk with sidecar metadata and system trash deletion.

mod create_entries;
mod delete_entries;
mod edit_info;
mod list_entries;
mod move_entries;
mod resolve_entry;
mod send_trash;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::write_atomically::FileStamp;
use kingfisher_app::browse_files::{
    BrowseError, EntryPath, FileEntry, FileKind, FileShelf, MoveEntry, NewFile, NewFolder,
    RenameEntry,
};
use send_trash::{SystemTrash, TrashSender};

/// Cached game count for one file stamp.
struct CachedCount {
    stamp: FileStamp,
    count: usize,
}

/// A folder tree of PGN files below one root directory.
pub struct DiskShelf {
    root: PathBuf,
    counts: Mutex<HashMap<PathBuf, CachedCount>>,
    trash: Box<dyn TrashSender>,
}

impl DiskShelf {
    /// Opens or creates the shelf root and rejects a root that is not a folder.
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, BrowseError> {
        let resolved = resolve_entry::prepare_root(&root.into())?;
        Ok(Self {
            root: resolved,
            counts: Mutex::new(HashMap::new()),
            trash: Box::new(SystemTrash),
        })
    }

    #[cfg(test)]
    fn with_trash(
        root: impl Into<PathBuf>,
        trash: Box<dyn TrashSender>,
    ) -> Result<Self, BrowseError> {
        let resolved = resolve_entry::prepare_root(&root.into())?;
        Ok(Self {
            root: resolved,
            counts: Mutex::new(HashMap::new()),
            trash,
        })
    }
}

impl FileShelf for DiskShelf {
    fn list(&self, count_games: fn(&str) -> usize) -> Result<Vec<FileEntry>, BrowseError> {
        list_entries::list(self, count_games)
    }

    fn create_file(&self, request: &NewFile) -> Result<EntryPath, BrowseError> {
        create_entries::create_file(self, request)
    }

    fn create_folder(&self, request: &NewFolder) -> Result<EntryPath, BrowseError> {
        create_entries::create_folder(self, request)
    }

    fn rename(&self, request: &RenameEntry) -> Result<EntryPath, BrowseError> {
        move_entries::rename(self, request)
    }

    fn move_entry(&self, request: &MoveEntry) -> Result<EntryPath, BrowseError> {
        move_entries::move_entry(self, request)
    }

    fn duplicate(&self, path: &EntryPath) -> Result<EntryPath, BrowseError> {
        create_entries::duplicate(self, path)
    }

    fn delete(&self, path: &EntryPath) -> Result<(), BrowseError> {
        delete_entries::delete(self, path)
    }

    fn set_kind(&self, path: &EntryPath, kind: FileKind) -> Result<(), BrowseError> {
        edit_info::set_kind(self, path, kind)
    }
}

#[cfg(test)]
mod tests;
