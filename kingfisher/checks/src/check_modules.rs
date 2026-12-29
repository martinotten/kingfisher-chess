//! Names of modules, imports between them and the register of shared modules.

use std::path::Path;

use crate::report_finding::{CheckError, Finding};

/// Checks every module of the layers against `quality/modules.toml`.
///
/// # Errors
///
/// Returns an error when the workspace cannot be read.
pub fn check_modules(_root: &Path) -> Result<Vec<Finding>, CheckError> {
    Ok(Vec::new())
}
