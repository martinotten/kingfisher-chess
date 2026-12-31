//! The filesystem port used by the file browser flow.

use std::io::{self, BufRead};

use super::error::BrowseError;
use super::{EntryPath, FileEntry, FileKind, FileName};

const DEFAULT_PGN: &str = "[Event \"?\"]\n[Site \"?\"]\n[Date \"????.??.??\"]\n[Round \"?\"]\n[White \"?\"]\n[Black \"?\"]\n[Result \"*\"]\n\n*\n";

/// Streaming game counter over a buffered reader.
pub type GameCounter<'a> = &'a dyn Fn(&mut dyn BufRead) -> io::Result<u64>;

/// A new PGN file to create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFile {
    parent: EntryPath,
    name: FileName,
    kind: FileKind,
    contents: String,
}

impl NewFile {
    /// Builds a validated file request; invalid kinds and names are refused.
    pub fn new(
        parent: EntryPath,
        name: FileName,
        kind: FileKind,
        contents: Option<&str>,
    ) -> Result<Self, BrowseError> {
        if kind == FileKind::Folder {
            return Err(BrowseError::InvalidKind);
        }
        Ok(Self {
            parent,
            name,
            kind,
            contents: contents.unwrap_or(DEFAULT_PGN).to_owned(),
        })
    }

    /// Folder that receives the file; the root folder is allowed.
    pub fn parent(&self) -> &EntryPath {
        &self.parent
    }

    /// Validated file stem.
    pub fn name(&self) -> &FileName {
        &self.name
    }

    /// Kind stored in the sidecar file.
    pub fn kind(&self) -> FileKind {
        self.kind
    }

    /// Exact PGN text to write.
    pub fn contents(&self) -> &str {
        &self.contents
    }
}

/// A new folder to create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFolder {
    parent: EntryPath,
    name: FileName,
}

impl NewFolder {
    /// Builds a folder request from a validated name.
    pub fn new(parent: EntryPath, name: FileName) -> Self {
        Self { parent, name }
    }

    /// Folder that receives the new folder; the root folder is allowed.
    pub fn parent(&self) -> &EntryPath {
        &self.parent
    }

    /// Validated folder name.
    pub fn name(&self) -> &FileName {
        &self.name
    }
}

/// A rename request for a file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameEntry {
    path: EntryPath,
    new_name: FileName,
}

impl RenameEntry {
    /// Builds a rename request from a validated name.
    pub fn new(path: EntryPath, new_name: FileName) -> Self {
        Self { path, new_name }
    }

    /// Entry to rename.
    pub fn path(&self) -> &EntryPath {
        &self.path
    }

    /// Validated new file stem or folder name.
    pub fn new_name(&self) -> &FileName {
        &self.new_name
    }
}

/// A move request into another folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveEntry {
    path: EntryPath,
    target_folder: EntryPath,
}

impl MoveEntry {
    /// Builds a move request.
    pub fn new(path: EntryPath, target_folder: EntryPath) -> Self {
        Self {
            path,
            target_folder,
        }
    }

    /// Entry to move.
    pub fn path(&self) -> &EntryPath {
        &self.path
    }

    /// Folder that receives the entry; the root folder is allowed.
    pub fn target_folder(&self) -> &EntryPath {
        &self.target_folder
    }
}

/// Blocking storage for PGN files and their sidecar metadata.
pub trait FileShelf: Send + Sync {
    /// Lists entries from filesystem metadata without opening PGN files.
    fn list(&self) -> Result<Vec<FileEntry>, BrowseError>;

    /// Counts games in one PGN file by streaming through a buffered reader.
    fn count_games(&self, path: &EntryPath, count: GameCounter<'_>) -> Result<u64, BrowseError>;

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
