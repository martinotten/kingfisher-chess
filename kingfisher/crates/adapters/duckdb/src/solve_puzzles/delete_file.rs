//! Removes a puzzle database file.

use std::fs;
use std::io;
use std::path::Path;

use kingfisher_app::solve_puzzles::SolvePuzzlesError;

/// Deletes the database file; a missing file is not an error.
pub(crate) fn delete_database(path: &Path) -> Result<(), SolvePuzzlesError> {
    super::open_database::forget(path);
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            Err(SolvePuzzlesError::ReadOnlyFolder(path.to_path_buf()))
        }
        Err(error) => Err(SolvePuzzlesError::DatabaseFailed(error.to_string())),
    }
}
