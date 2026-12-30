//! The filesystem port used by the file browser flow.

use super::error::BrowseError;
use super::{EntryPath, FileEntry, FileKind};

/// A new PGN file to create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFile {
    /// Folder that receives the file; the root folder is allowed.
    pub parent: EntryPath,
    /// Requested name, with or without a `.pgn` suffix.
    pub name: String,
    /// Kind stored in the sidecar file.
    pub kind: FileKind,
    /// Initial PGN text, or no content for an empty game.
    pub contents: Option<String>,
}

/// A new folder to create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFolder {
    /// Folder that receives the new folder; the root folder is allowed.
    pub parent: EntryPath,
    /// Requested folder name.
    pub name: String,
}

/// A rename request for a file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameEntry {
    /// Entry to rename.
    pub path: EntryPath,
    /// Requested name, with or without a `.pgn` suffix for files.
    pub new_name: String,
}

/// A move request into another folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveEntry {
    /// Entry to move.
    pub path: EntryPath,
    /// Folder that receives the entry; the root folder is allowed.
    pub target_folder: EntryPath,
}

/// Blocking storage for PGN files and their sidecar metadata.
pub trait FileShelf: Send + Sync {
    /// Lists the folder tree below the shelf root.
    ///
    /// `count_games` receives the PGN text of each file and returns its game
    /// count; the shelf caches the result per file stamp.
    fn list(&self, count_games: fn(&str) -> usize) -> Result<Vec<FileEntry>, BrowseError>;

    /// Creates a PGN file with its sidecar without overwriting anything.
    fn create_file(&self, request: &NewFile) -> Result<EntryPath, BrowseError>;

    /// Creates a folder without overwriting anything.
    fn create_folder(&self, request: &NewFolder) -> Result<EntryPath, BrowseError>;

    /// Renames a file with its sidecar, or a folder, without overwriting.
    fn rename(&self, request: &RenameEntry) -> Result<EntryPath, BrowseError>;

    /// Moves a file with its sidecar, or a folder, into another folder.
    fn move_entry(&self, request: &MoveEntry) -> Result<EntryPath, BrowseError>;

    /// Copies a file and its sidecar to the first free copy name.
    fn duplicate(&self, path: &EntryPath) -> Result<EntryPath, BrowseError>;

    /// Moves a file with its sidecar, or a folder, to the system trash.
    fn delete(&self, path: &EntryPath) -> Result<(), BrowseError>;

    /// Stores a new file kind while preserving tags and unknown sidecar fields.
    fn set_kind(&self, path: &EntryPath, kind: FileKind) -> Result<(), BrowseError>;
}
