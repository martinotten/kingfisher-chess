//! User-level file operations that validate names before touching the shelf.

use super::{
    BrowseError, EntryPath, FileEntry, FileKind, FileName, FileShelf, NewFile, NewFolder,
    RenameEntry,
};

/// Lists the shelf root and returns the entries of the folder tree.
///
/// # Errors
///
/// Returns the storage failure reported by the shelf.
pub fn list_entries(shelf: &dyn FileShelf) -> Result<Vec<FileEntry>, BrowseError> {
    shelf.list()
}

/// Creates a PGN file below `parent` after validating the file name and kind.
///
/// # Errors
///
/// Returns a validation or storage failure.
pub fn create_file(
    shelf: &dyn FileShelf,
    parent: EntryPath,
    name: &str,
    kind: FileKind,
) -> Result<EntryPath, BrowseError> {
    let name = FileName::file(name)?;
    let request = NewFile::new(parent, name, kind, None)?;
    shelf.create_file(&request)
}

/// Creates a folder below `parent` after validating its name.
///
/// # Errors
///
/// Returns a validation or storage failure.
pub fn create_folder(
    shelf: &dyn FileShelf,
    parent: EntryPath,
    name: &str,
) -> Result<EntryPath, BrowseError> {
    let name = FileName::new(name)?;
    shelf.create_folder(&NewFolder::new(parent, name))
}

/// Renames a PGN file or folder after validating the new name.
///
/// # Errors
///
/// Returns a validation or storage failure.
pub fn rename_entry(
    shelf: &dyn FileShelf,
    path: EntryPath,
    name: &str,
    folder: bool,
) -> Result<EntryPath, BrowseError> {
    let validated = if folder {
        FileName::new(name)?
    } else {
        FileName::file(name)?
    };
    shelf.rename(&RenameEntry::new(path, validated))
}

/// Removes a PGN file or folder through the shelf's trash operation.
///
/// # Errors
///
/// Returns the storage failure reported by the shelf.
pub fn remove_entry(shelf: &dyn FileShelf, path: &EntryPath) -> Result<(), BrowseError> {
    shelf.delete(path)
}
