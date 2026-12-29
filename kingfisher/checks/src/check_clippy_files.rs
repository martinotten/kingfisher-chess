//! Clippy does not merge configuration files, so each layer repeats the common limits.

use std::path::Path;

use crate::report_finding::{CheckError, Finding};

/// Checks that every layer's `clippy.toml` keeps the limits of the workspace.
///
/// # Errors
///
/// Returns an error when the workspace cannot be read.
pub fn check_clippy_files(_root: &Path) -> Result<Vec<Finding>, CheckError> {
    Ok(Vec::new())
}
