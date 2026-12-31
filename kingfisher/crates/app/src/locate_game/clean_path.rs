//! One file has one path, however the system spells it.

use std::path::{Path, PathBuf};

/// Removes the Windows verbatim prefix from a canonical path for display and
/// storage. Non-Windows platforms keep the path unchanged.
pub fn clean_canonical_path(path: &Path, windows: bool) -> PathBuf {
    if !windows {
        return path.to_path_buf();
    }
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}
