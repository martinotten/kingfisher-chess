//! Small seam over the system trash so tests can simulate success and failure.

use std::path::{Path, PathBuf};

/// The system trash refused one or more paths.
#[derive(Debug)]
pub(super) struct TrashFailure;

/// Moves paths to a trash; the system implementation uses the OS trash.
pub(super) trait TrashSender: Send + Sync {
    fn send(&self, paths: &[PathBuf]) -> Result<(), TrashFailure>;
}

/// Default sender backed by the `trash` crate.
pub(super) struct SystemTrash;

impl TrashSender for SystemTrash {
    fn send(&self, paths: &[PathBuf]) -> Result<(), TrashFailure> {
        trash::delete_all(paths).map_err(|_| TrashFailure)
    }
}

/// Whether a path exists, including a dangling symbolic link.
pub(super) fn path_exists(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Whether a path is a symbolic link, including a dangling one.
pub(super) fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
}
