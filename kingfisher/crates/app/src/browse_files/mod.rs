//! Folder tree of PGN files, plus create, rename, move, duplicate and delete.

mod edit_browser;
mod error;
mod filter_entries;
mod port;
mod sort_entries;
mod validate_name;

use std::path::{Component, Path, PathBuf};

pub use edit_browser::{FileBrowser, FileRow};
pub use error::BrowseError;
pub use port::{FileShelf, MoveEntry, NewFile, NewFolder, RenameEntry};

/// Kind of an entry in the file tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    /// A folder that contains other entries.
    Folder,
    /// A game collection.
    Game,
    /// An opening repertoire.
    Repertoire,
    /// A tournament file.
    Tournament,
    /// A puzzle collection.
    Puzzle,
    /// Any other PGN file.
    Other,
}

impl FileKind {
    /// File kinds in display order, without folders.
    pub const FILE_KINDS: [Self; 5] = [
        Self::Game,
        Self::Repertoire,
        Self::Tournament,
        Self::Puzzle,
        Self::Other,
    ];

    /// Stable name used in the sidecar file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Game => "game",
            Self::Repertoire => "repertoire",
            Self::Tournament => "tournament",
            Self::Puzzle => "puzzle",
            Self::Other => "other",
        }
    }

    /// Parses a name written by [`Self::as_str`].
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "folder" => Some(Self::Folder),
            "game" => Some(Self::Game),
            "repertoire" => Some(Self::Repertoire),
            "tournament" => Some(Self::Tournament),
            "puzzle" => Some(Self::Puzzle),
            "other" => Some(Self::Other),
            _ => None,
        }
    }
}

/// A path relative to the shelf root, with no parent or absolute components.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryPath(PathBuf);

impl EntryPath {
    /// The root folder itself, represented by an empty path.
    pub fn root() -> Self {
        Self(PathBuf::new())
    }

    /// Builds a relative path and rejects escapes and non-UTF-8 components.
    pub fn from_path(path: PathBuf) -> Result<Self, BrowseError> {
        for component in path.components() {
            match component {
                Component::Normal(part) if part.to_str().is_some() && !part.is_empty() => {}
                _ => return Err(BrowseError::InvalidName),
            }
        }
        Ok(Self(path))
    }

    /// Joins a validated name below this folder.
    pub fn join_name(&self, name: &str) -> Result<Self, BrowseError> {
        let name = validate_name(name)?;
        let mut path = self.0.clone();
        path.push(name);
        Self::from_path(path)
    }

    /// The underlying relative path.
    pub fn as_path(&self) -> &Path {
        &self.0
    }

    /// Whether this is the root folder.
    pub fn is_root(&self) -> bool {
        self.0.as_os_str().is_empty()
    }

    /// The last component, if any.
    pub fn name(&self) -> Option<&str> {
        self.0.file_name().and_then(|name| name.to_str())
    }

    /// Whether this path is the other path or lies below it.
    pub fn starts_with(&self, other: &Self) -> bool {
        self.0.starts_with(&other.0)
    }
}

/// One folder or PGN file in the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    /// Relative path of the folder or `.pgn` file.
    pub path: EntryPath,
    /// Display name without the `.pgn` suffix for files.
    pub name: String,
    /// Folder or file kind from the sidecar file.
    pub kind: FileKind,
    /// Tags stored in the sidecar file.
    pub tags: Vec<String>,
    /// Number of games in a PGN file, counted by the caller's function.
    pub game_count: usize,
    /// Nested entries of a folder; empty for files.
    pub children: Vec<FileEntry>,
}

impl FileEntry {
    /// Finds an entry by relative path in this subtree.
    pub fn find(&self, path: &EntryPath) -> Option<&Self> {
        if &self.path == path {
            return Some(self);
        }
        self.children.iter().find_map(|child| child.find(path))
    }
}

/// Trims and validates a file or folder name for every supported platform.
pub fn validate_name(name: &str) -> Result<String, BrowseError> {
    validate_name::validate(name)
}

/// Validates a requested PGN name and returns its stem without `.pgn`.
pub fn file_stem(name: &str) -> Result<String, BrowseError> {
    validate_name::stem(name)
}

/// Rejects the folder kind where a file kind is required.
pub fn validate_file_kind(kind: FileKind) -> Result<(), BrowseError> {
    validate_name::kind(kind)
}

/// Returns trimmed PGN text or the default empty game when nothing was given.
pub fn normalize_contents(contents: Option<&str>) -> String {
    validate_name::contents(contents)
}

/// Sorts entries recursively, folders first and names case-insensitively.
pub fn sort_entries(entries: &mut [FileEntry]) {
    sort_entries::sort(entries);
}

/// Filters entries by text and kind, pruning folders that lose all children.
pub fn filter_entries(
    entries: &[FileEntry],
    search: &str,
    kind: Option<FileKind>,
) -> Vec<FileEntry> {
    filter_entries::filter(entries, search, kind)
}

/// Creates a PGN file with its sidecar after validating the request.
pub fn create_file(shelf: &dyn FileShelf, request: &NewFile) -> Result<EntryPath, BrowseError> {
    validate_file_kind(request.kind)?;
    file_stem(&request.name)?;
    shelf.create_file(request)
}

/// Creates a folder after validating its name.
pub fn create_folder(shelf: &dyn FileShelf, request: &NewFolder) -> Result<EntryPath, BrowseError> {
    validate_name(&request.name)?;
    shelf.create_folder(request)
}

/// Renames an entry after validating the new name and source.
pub fn rename_entry(
    shelf: &dyn FileShelf,
    request: &RenameEntry,
) -> Result<EntryPath, BrowseError> {
    require_entry(&request.path)?;
    validate_name(&request.new_name)?;
    shelf.rename(request)
}

/// Moves an entry into a folder after rejecting a move into itself.
pub fn move_entry(shelf: &dyn FileShelf, request: &MoveEntry) -> Result<EntryPath, BrowseError> {
    require_entry(&request.path)?;
    if request.target_folder.starts_with(&request.path) {
        return Err(BrowseError::InvalidMove);
    }
    shelf.move_entry(request)
}

/// Duplicates a file after rejecting the root path.
pub fn duplicate_entry(shelf: &dyn FileShelf, path: &EntryPath) -> Result<EntryPath, BrowseError> {
    require_entry(path)?;
    shelf.duplicate(path)
}

/// Deletes an entry to the system trash after rejecting the root path.
pub fn delete_entry(shelf: &dyn FileShelf, path: &EntryPath) -> Result<(), BrowseError> {
    require_entry(path)?;
    shelf.delete(path)
}

/// Changes a file kind after validating the kind and source.
pub fn change_kind(
    shelf: &dyn FileShelf,
    path: &EntryPath,
    kind: FileKind,
) -> Result<(), BrowseError> {
    require_entry(path)?;
    validate_file_kind(kind)?;
    shelf.set_kind(path, kind)
}

fn require_entry(path: &EntryPath) -> Result<(), BrowseError> {
    if path.is_root() {
        Err(BrowseError::NotFound)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
