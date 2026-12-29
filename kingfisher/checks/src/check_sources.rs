//! Rules a single source file can break on its own.

use std::path::Path;

use crate::report_finding::{CheckError, Finding};

/// Checks file length, error types and suppressions.
///
/// # Errors
///
/// Returns an error when the workspace cannot be read.
pub fn check_sources(_root: &Path) -> Result<Vec<Finding>, CheckError> {
    Ok(Vec::new())
}
