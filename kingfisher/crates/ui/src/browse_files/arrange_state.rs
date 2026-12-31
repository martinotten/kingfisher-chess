//! Event and row types shared by the Files page modules.

use kingfisher_app::browse_files::{EntryPath, EntryStatus, FileKind, ModifiedTime};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VisibleRow {
    pub(crate) path: EntryPath,
    pub(crate) name: String,
    pub(crate) kind: FileKind,
    pub(crate) depth: usize,
    pub(crate) status: EntryStatus,
    pub(crate) game_count: Option<u64>,
    pub(crate) modified: Option<ModifiedTime>,
    pub(crate) selected: bool,
    pub(crate) expanded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FilesDialog {
    CreateFile,
    CreateFolder,
    Rename { path: EntryPath, folder: bool },
    Remove { path: EntryPath, name: String },
}

/// Something the user asked for on the Files page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowseFilesEvent {
    /// Load the tree from storage again.
    Refresh,
    /// Let the user pick another root folder.
    ChooseFolder,
    /// Create a PGN file in `parent`.
    CreateFile {
        /// Parent folder of the new file.
        parent: EntryPath,
        /// Unvalidated name entered by the user.
        name: String,
        /// Kind stored in the new file's sidecar.
        kind: FileKind,
    },
    /// Create a folder below `parent`.
    CreateFolder {
        /// Parent folder of the new folder.
        parent: EntryPath,
        /// Unvalidated name entered by the user.
        name: String,
    },
    /// Rename a file or folder.
    Rename {
        /// Entry to rename.
        path: EntryPath,
        /// Unvalidated new name.
        name: String,
        /// Whether the target is a folder.
        folder: bool,
    },
    /// Remove a file or folder after the user confirmed the question.
    Remove {
        /// Entry to remove.
        path: EntryPath,
    },
    /// Practise an opening repertoire.
    PracticeFile {
        /// Relative path of the file in the shelf.
        path: EntryPath,
    },
    /// Open a PGN file from the tree.
    OpenFile {
        /// Relative path of the file in the shelf.
        path: EntryPath,
    },
}
