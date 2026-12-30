//! Errors of the file browser flow.

use super::EntryPath;

/// Why a file browser operation did not complete.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BrowseError {
    /// A file or folder name was empty.
    #[error("a name is required")]
    EmptyName,
    /// The name cannot be used safely on every supported platform.
    #[error("the name is not valid on every platform")]
    InvalidName,
    /// A folder kind was given where a file kind is required.
    #[error("this kind is not valid for a file")]
    InvalidKind,
    /// Another entry or its sidecar file already uses this name.
    #[error("an entry with this name already exists")]
    AlreadyExists,
    /// The entry does not exist.
    #[error("the entry was not found")]
    NotFound,
    /// An entry cannot be moved inside itself.
    #[error("an entry cannot be moved into itself")]
    InvalidMove,
    /// The entry is a symbolic link or has the wrong kind.
    #[error("the entry is not a regular file or folder")]
    NotRegularFile,
    /// The target file is read-only.
    #[error("the file is read-only")]
    ReadOnly,
    /// A sidecar file exists but cannot be read as metadata.
    #[error("the sidecar file could not be understood")]
    InvalidInfo,
    /// The operating system did not move the entry to the trash.
    #[error("the entry could not be moved to the trash")]
    TrashFailed,
    /// The operation stopped after changing some files; these paths remain.
    #[error("the operation stopped partway; nothing was lost")]
    Partial {
        /// Relative paths of entries that remain after the partial change.
        kept: Vec<EntryPath>,
    },
    /// The filesystem rejected an operation.
    #[error("the filesystem operation failed")]
    Io,
}
