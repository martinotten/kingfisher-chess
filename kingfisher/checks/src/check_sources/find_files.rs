//! Locates the Rust files that the architecture rules cover.

use std::fs;
use std::path::{Path, PathBuf};

use crate::report_finding::CheckError;

/// Collects every `.rs` file below `crates/**/src` and `checks/src`.
///
/// # Errors
///
/// Returns an error when a directory cannot be read.
pub(super) fn list_source_files(root: &Path) -> Result<Vec<PathBuf>, CheckError> {
    let mut files = Vec::new();
    collect_crate_sources(&root.join("crates"), &mut files)?;
    collect_rust_files(&root.join("checks").join("src"), &mut files)?;
    files.sort();
    files.dedup();
    Ok(files)
}

fn read_entries(dir: &Path) -> Result<fs::ReadDir, CheckError> {
    fs::read_dir(dir).map_err(|source| CheckError::Read {
        path: dir.to_path_buf(),
        source,
    })
}

fn collect_crate_sources(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), CheckError> {
    for entry in read_entries(dir)? {
        let entry = entry.map_err(|source| CheckError::Read {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if !path.is_dir() || has_name(&path, "target") {
            continue;
        }
        if has_name(&path, "src") {
            collect_rust_files(&path, out)?;
        } else {
            collect_crate_sources(&path, out)?;
        }
    }
    Ok(())
}

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), CheckError> {
    for entry in read_entries(dir)? {
        let entry = entry.map_err(|source| CheckError::Read {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if path.is_dir() {
            if !has_name(&path, "target") {
                collect_rust_files(&path, out)?;
            }
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn has_name(path: &Path, name: &str) -> bool {
    path.file_name().and_then(|value| value.to_str()) == Some(name)
}
