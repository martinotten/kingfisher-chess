//! Opening a PGN file through the blocking port.

use std::path::Path;

use super::error::OpenGameError;
use super::index_games::OpenedFile;
use super::port::GameFileReader;
use super::read_file::FileText;

/// Reads and indexes a PGN file.
///
/// # Errors
///
/// Returns a typed [`OpenGameError`] for missing, empty, oversized, UTF-16,
/// unreadable or non-regular files.
pub fn open_file(port: &dyn GameFileReader, path: &Path) -> Result<OpenedFile, OpenGameError> {
    let file_bytes = port.read_file(path)?;
    if file_bytes.bytes.is_empty() {
        return Err(OpenGameError::Empty(path.to_path_buf()));
    }
    let file = FileText::decode(&file_bytes.path, &file_bytes.bytes, file_bytes.stamp)?;
    if file.text().trim().is_empty() {
        return Err(OpenGameError::Empty(path.to_path_buf()));
    }
    Ok(OpenedFile::new(file_bytes.path, file))
}
