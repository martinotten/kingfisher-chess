//! PGN folder tree on disk with sidecar metadata and system trash deletion.

mod count_entries;
mod create_entries;
mod delete_entries;
mod edit_info;
mod list_entries;
mod move_entries;
mod resolve_entry;
mod send_trash;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::SystemTime;

use kingfisher_app::browse_files::{
    BrowseError, EntryPath, FileEntry, FileKind, FileShelf, GameCounter, MoveEntry, NewFile,
    NewFolder, RenameEntry,
};
use send_trash::{SystemTrash, TrashSender};

/// File identity used to validate a cached game count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CountStamp {
    pub(super) size: u64,
    pub(super) modified: Option<SystemTime>,
}

impl CountStamp {
    pub(super) fn of(metadata: &std::fs::Metadata) -> Self {
        Self {
            size: metadata.len(),
            modified: metadata.modified().ok(),
        }
    }
}

/// Cached game count keyed by file size and modification time.
struct CachedCount {
    stamp: CountStamp,
    count: u64,
}

/// A folder tree of PGN files below one root directory.
pub struct DiskShelf {
    root: PathBuf,
    counts: Mutex<HashMap<PathBuf, CachedCount>>,
    trash: Box<dyn TrashSender>,
}

impl DiskShelf {
    /// Opens or creates the shelf root, following a symbolic-link root.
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
    fn list(&self) -> Result<Vec<FileEntry>, BrowseError> {
        list_entries::list(self)
    }

    fn count_games(&self, path: &EntryPath, count: GameCounter<'_>) -> Result<u64, BrowseError> {
        count_entries::count_games(self, path, count)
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
