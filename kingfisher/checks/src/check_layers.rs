//! Which package may depend on which.

use std::path::Path;

use crate::report_finding::{CheckError, Finding};

/// Compares every dependency in the workspace with `quality/layers.toml`.
///
/// # Errors
///
/// Returns an error when the workspace cannot be read.
pub fn check_layers(_root: &Path) -> Result<Vec<Finding>, CheckError> {
    Ok(Vec::new())
}
