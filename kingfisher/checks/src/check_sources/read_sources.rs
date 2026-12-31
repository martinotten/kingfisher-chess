//! Reads and parses every source file once.

use std::fs;
use std::path::{Path, PathBuf};

use crate::report_finding::CheckError;

/// One parsed Rust source file.
pub(super) struct SourceFile {
    /// Absolute or workspace-relative path used for module resolution.
    pub(super) path: PathBuf,
    /// Path shown in findings, relative to the workspace root.
    pub(super) relative: PathBuf,
    /// Original text, needed for comments and line counts.
    pub(super) source: String,
    /// Syntax tree of the text.
    pub(super) syntax: syn::File,
}

/// Reads and parses all files.
///
/// # Errors
///
/// Returns an error when a file cannot be read or parsed.
pub(super) fn read_sources(root: &Path, paths: &[PathBuf]) -> Result<Vec<SourceFile>, CheckError> {
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        files.push(read_source(root, path)?);
    }
    Ok(files)
}

fn read_source(root: &Path, path: &Path) -> Result<SourceFile, CheckError> {
    let source = fs::read_to_string(path).map_err(|source| CheckError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let syntax = syn::parse_file(&source).map_err(|error| CheckError::Parse {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    let relative = path.strip_prefix(root).unwrap_or(path).to_path_buf();
    Ok(SourceFile {
        path: path.to_path_buf(),
        relative,
        source,
        syntax,
    })
}
