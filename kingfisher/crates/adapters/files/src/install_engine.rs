//! Installed engine files: unpacking archives and cleaning failed installs.

mod install_archive;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use kingfisher_app::install_engine::{DownloadedEngine, EngineEntry, EngineError};

pub use install_archive::{install_archive, installed_cleanup};

/// Creates the downloads folder and returns the archive path for `entry` below `engines_root`.
///
/// # Errors
///
/// Returns [`EngineError::Storage`] when the downloads folder cannot be created.
pub fn prepare_archive_path(
    engines_root: &Path,
    entry: &EngineEntry,
) -> Result<PathBuf, EngineError> {
    let download_dir = engines_root.join("downloads");
    std::fs::create_dir_all(&download_dir).map_err(|_| EngineError::Storage)?;
    let name: String = entry
        .name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '_'
            }
        })
        .collect();
    let version: String = entry
        .version
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        })
        .collect();
    let file = if version.is_empty() {
        format!("{name}.archive")
    } else {
        format!("{name}-{version}.archive")
    };
    Ok(download_dir.join(file))
}

/// Removes a downloaded archive; a missing archive is already clean.
pub fn remove_archive(path: &Path) {
    drop(std::fs::remove_file(path));
}

/// Removes installed files after a failed probe or a discarded download.
///
/// Missing files count as already removed. Other failures are reported as storage errors.
///
/// # Errors
///
/// Returns [`EngineError::Storage`] when an existing file or folder cannot be removed.
pub fn discard_download(download: &DownloadedEngine) -> Result<(), EngineError> {
    let path: &Path = download.cleanup_path();
    let result = if download.cleanup_is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(EngineError::Storage),
    }
}

/// Moves an installed engine folder to the operating system trash.
///
/// A missing folder is already removed.
///
/// # Errors
///
/// Returns [`EngineError::Trash`] when the system refuses to move an existing folder.
pub fn trash_installed(folder: &Path) -> Result<(), EngineError> {
    if std::fs::symlink_metadata(folder).is_err() {
        return Ok(());
    }
    match trash::delete_all([folder]) {
        Ok(()) => Ok(()),
        Err(_) if std::fs::symlink_metadata(folder).is_err() => Ok(()),
        Err(_) => Err(EngineError::Trash),
    }
}
