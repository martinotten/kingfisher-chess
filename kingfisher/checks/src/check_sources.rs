//! Rules a single source file can break on its own.

mod check_hidden_state;
mod check_limits;
mod check_returns;
mod check_suppressions;
mod count_lines;
mod find_files;
mod find_test_only;
mod find_unused;
mod read_attributes;
mod read_comments;
mod read_sources;

use std::path::Path;

use crate::report_finding::{CheckError, Finding};

/// Checks file length, error types, suppressions, hidden state and unused items.
///
/// # Errors
///
/// Returns an error when the workspace cannot be read.
pub fn check_sources(root: &Path) -> Result<Vec<Finding>, CheckError> {
    let paths = find_files::list_source_files(root)?;
    let files = read_sources::read_sources(root, &paths)?;
    let test_only = find_test_only::find_test_only_files(&files);
    let mut findings = Vec::new();
    for file in &files {
        if !test_only.contains(&file.path)
            && let Some(finding) = count_lines::check_file_length(file)
        {
            findings.push(finding);
        }
        if !test_only.contains(&file.path) {
            findings.extend(check_hidden_state::check_hidden_state(file));
            findings.extend(check_limits::check_limits(file));
        }
        findings.extend(check_returns::check_returns(file));
        findings.extend(check_suppressions::check_suppressions(file));
        findings.extend(read_comments::check_old_app(file));
    }
    findings.extend(find_unused::find_unused(&files, &test_only));
    Ok(findings)
}

#[cfg(test)]
mod check_hidden_tests;
#[cfg(test)]
mod tests;
