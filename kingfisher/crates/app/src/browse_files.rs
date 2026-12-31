//! Folder tree of PGN files and the decisions and state around it.

mod apply_operations;
mod browse_state;
mod count_games;
mod edit_browser;
mod error;
mod filter_entries;
mod port;
mod sort_entries;
mod validate_name;

use crate::remember_choice::{Choice, ChoiceStore, StoreError};

use std::path::{Component, Path, PathBuf};

pub use apply_operations::{create_file, create_folder, list_entries, remove_entry, rename_entry};

/// Key under which the chosen Files page root folder is remembered.
pub const ROOT_KEY: &str = "browse_files.root";

/// Reads the remembered root folder; invalid or missing values yield `None`.
pub fn load_root(store: &dyn ChoiceStore) -> (Option<PathBuf>, bool) {
    Choice::new(ROOT_KEY, |root: &Option<PathBuf>| {
        root.as_ref()
            .is_none_or(|path| !path.as_os_str().is_empty())
    })
    .read(store)
}

/// Stores the chosen root folder so it survives a restart.
///
/// # Errors
///
/// Returns a [`StoreError`] when the folder is empty or cannot be stored.
pub fn save_root(store: &dyn ChoiceStore, root: &Path) -> Result<(), StoreError> {
    if root.as_os_str().is_empty() {
        return Err(StoreError::Invalid);
    }
    Choice::new(ROOT_KEY, |root: &Option<PathBuf>| {
        root.as_ref()
            .is_none_or(|path| !path.as_os_str().is_empty())
    })
    .write(store, &Some(root.to_path_buf()))
}
pub use edit_browser::{FileBrowser, FileRow};

/// Calendar date of a file change, in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ModifiedTime {
    year: i32,
    month: u8,
    day: u8,
}

impl ModifiedTime {
    /// Derives the UTC date from filesystem time.
    pub fn from_system_time(time: std::time::SystemTime) -> Option<Self> {
        let nanos =
            i128::try_from(time.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos()).ok()?;
        let timestamp = jiff::Timestamp::from_nanosecond(nanos).ok()?;
        let date = timestamp.to_zoned(jiff::tz::TimeZone::UTC).date();
        let month = u8::try_from(date.month()).ok()?;
        let day = u8::try_from(date.day()).ok()?;
        Some(Self {
            year: i32::from(date.year()),
            month,
            day,
        })
    }

    /// Calendar year.
    pub const fn year(self) -> i32 {
        self.year
    }

    /// Calendar month from 1 to 12.
    pub const fn month(self) -> u8 {
        self.month
    }

    /// Calendar day from 1 to 31.
    pub const fn day(self) -> u8 {
        self.day
    }
}
pub use browse_state::{FileChange, FilesSession};
pub use count_games::count_games;
pub use error::BrowseError;
pub use port::{FileShelf, GameCounter, MoveEntry, NewFile, NewFolder, RenameEntry};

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

/// Whether a folder could be read while listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryStatus {
    /// The entry was read normally.
    Readable,
    /// The entry exists but its contents could not be read.
    Unreadable,
}

/// A validated file or folder name, safe on every supported platform.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileName(String);

impl FileName {
    /// Validates a general file or folder name.
    pub fn new(name: &str) -> Result<Self, BrowseError> {
        validate_name::validate(name).map(Self)
    }

    /// Validates a PGN file name and strips an optional `.pgn` suffix.
    pub fn file(name: &str) -> Result<Self, BrowseError> {
        validate_name::stem(name).map(Self)
    }

    /// The validated name or file stem.
    pub fn as_str(&self) -> &str {
        &self.0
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
        let name = validate_name::validate(name)?;
        self.push_name(&name)
    }

    pub(super) fn push_name(&self, name: &str) -> Result<Self, BrowseError> {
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

    pub(super) fn replace_prefix(&self, from: &Self, to: &Self) -> Self {
        let Ok(rest) = self.0.strip_prefix(&from.0) else {
            return self.clone();
        };
        let mut path = to.0.clone();
        path.push(rest);
        Self(path)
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
    /// Number of games once counted; absent until a counting job fills it.
    pub game_count: Option<u64>,
    /// Whether the folder could be read.
    pub status: EntryStatus,
    /// Last modification date when the filesystem reported one.
    pub modified: Option<ModifiedTime>,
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

    pub(super) fn find_mut(&mut self, path: &EntryPath) -> Option<&mut Self> {
        if &self.path == path {
            return Some(self);
        }
        self.children
            .iter_mut()
            .find_map(|child| child.find_mut(path))
    }
}

/// Whether a rename target conflicts with an existing different file.
pub fn destination_conflicts(destination_exists: bool, same_file: bool) -> bool {
    destination_exists && !same_file
}

#[cfg(test)]
mod tests;
