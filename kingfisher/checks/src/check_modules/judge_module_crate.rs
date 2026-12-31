//! Reports crate folders below `crates/` that the check does not know.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::report_finding::{CheckError, Finding, Severity};

use super::read_modules::CRATES;

/// Reports every unknown crate folder below `crates/`.
pub(crate) fn judge_module_crates(root: &Path) -> Result<Vec<Finding>, CheckError> {
    let crates_root = root.join("crates");
    if !crates_root.is_dir() {
        return Ok(Vec::new());
    }
    let mut dirs = Vec::new();
    collect_candidate_dirs(&crates_root, Path::new("crates"), &mut dirs)?;
    let known: BTreeSet<String> = CRATES
        .iter()
        .map(|spec| spec.folder.to_owned())
        .filter(|folder| folder.starts_with("crates/"))
        .collect();
    let mut findings = Vec::new();
    for rel in dirs {
        let key = rel.to_string_lossy().replace('\\', "/");
        if known.contains(&key) {
            continue;
        }
        findings.push(Finding {
            severity: Severity::Error,
            rule: "module-crate",
            file: rel.join("Cargo.toml"),
            line: None,
            message: format!(
                "folder `{key}` below `crates/` is not a crate in ARCHITECTURE.md; \
                 register it and check it or remove it"
            ),
        });
    }
    Ok(findings)
}

fn read_error(path: &Path, source: std::io::Error) -> CheckError {
    CheckError::Read {
        path: path.to_path_buf(),
        source,
    }
}

fn collect_candidate_dirs(
    dir: &Path,
    rel_dir: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<(), CheckError> {
    let entries = fs::read_dir(dir).map_err(|source| read_error(dir, source))?;
    let mut children = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| read_error(dir, source))?;
        let path = entry.path();
        if path.is_dir() {
            let rel = rel_dir.join(entry.file_name());
            children.push((path, rel));
        }
    }
    children.sort();
    for (path, rel) in children {
        let candidate = path.join("Cargo.toml").is_file() || path.join("src").is_dir();
        if candidate {
            out.push(rel);
        } else {
            collect_candidate_dirs(&path, &rel, out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_without_crates_has_no_unknown_crates() {
        let dir = tempfile::tempdir().expect("temp");
        let findings = judge_module_crates(dir.path()).expect("missing crates folder");
        assert!(findings.is_empty());
    }

    #[test]
    fn missing_directory_is_a_read_error() {
        let dir = tempfile::tempdir().expect("temp");
        let mut out = Vec::new();
        let error =
            collect_candidate_dirs(&dir.path().join("missing"), Path::new("crates"), &mut out)
                .expect_err("missing dir");
        assert!(matches!(error, CheckError::Read { .. }));
    }
}
