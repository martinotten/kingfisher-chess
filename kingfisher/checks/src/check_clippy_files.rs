//! Clippy does not merge configuration files, so each layer repeats the common limits.

use std::fs;
use std::path::{Path, PathBuf};

use crate::report_finding::{CheckError, Finding, Severity};

const ALLOWED_EXTRA_KEYS: [&str; 3] = [
    "disallowed-methods",
    "disallowed-types",
    "disallowed-macros",
];

/// Checks that every layer's `clippy.toml` keeps the limits of the workspace.
///
/// # Errors
///
/// Returns an error when the workspace cannot be read.
pub fn check_clippy_files(root: &Path) -> Result<Vec<Finding>, CheckError> {
    let root_path = root.join("clippy.toml");
    let root_config = read_config(&root_path)?;
    let mut findings = Vec::new();
    for path in collect_configs(root, &root_path)? {
        let config = read_config(&path)?;
        findings.extend(compare_config(root, &root_config, &path, &config));
    }
    findings.extend(find_missing_configs(root)?);
    Ok(findings)
}

struct ClippyConfig {
    table: toml::Table,
    text: String,
}

fn read_config(path: &Path) -> Result<ClippyConfig, CheckError> {
    let text = fs::read_to_string(path).map_err(|source| CheckError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let table = text
        .parse::<toml::Table>()
        .map_err(|error| CheckError::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    Ok(ClippyConfig { table, text })
}

fn compare_config(
    root: &Path,
    root_config: &ClippyConfig,
    path: &Path,
    config: &ClippyConfig,
) -> Vec<Finding> {
    let relative = relative_path(root, path);
    let mut findings = Vec::new();
    for (key, root_value) in &root_config.table {
        match config.table.get(key) {
            None => findings.push(finding(
                relative.clone(),
                Some(1),
                format!("missing root key `{key}`"),
            )),
            Some(value) if value != root_value => findings.push(finding(
                relative.clone(),
                line_for_key(&config.text, key),
                format!("key `{key}` must keep the value from the root clippy.toml"),
            )),
            Some(_) => {}
        }
    }
    for key in config.table.keys() {
        if !root_config.table.contains_key(key) && !ALLOWED_EXTRA_KEYS.contains(&key.as_str()) {
            findings.push(finding(
                relative.clone(),
                line_for_key(&config.text, key),
                format!("extra key `{key}` is not allowed"),
            ));
        }
    }
    findings
}

fn finding(file: PathBuf, line: Option<usize>, message: String) -> Finding {
    Finding {
        severity: Severity::Error,
        rule: "clippy-limits",
        file,
        line,
        message,
    }
}

fn line_for_key(text: &str, key: &str) -> Option<usize> {
    let prefix = format!("{key} ");
    let assignment = format!("{key}=");
    text.lines()
        .position(|line| {
            let trimmed = line.trim_start();
            trimmed.starts_with(&prefix) || trimmed.starts_with(&assignment)
        })
        .map(|index| index + 1)
        .or(Some(1))
}

fn relative_path(root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(root).unwrap_or(path).to_path_buf()
}

fn collect_configs(root: &Path, root_path: &Path) -> Result<Vec<PathBuf>, CheckError> {
    let mut configs = Vec::new();
    collect_named_files(root, "clippy.toml", &mut configs)?;
    configs.retain(|path| path != root_path);
    configs.sort();
    Ok(configs)
}

fn collect_named_files(dir: &Path, name: &str, out: &mut Vec<PathBuf>) -> Result<(), CheckError> {
    for entry in read_entries(dir)? {
        let entry = entry.map_err(|source| CheckError::Read {
            path: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|value| value.to_str()) != Some("target") {
                collect_named_files(&path, name, out)?;
            }
        } else if path.file_name().and_then(|value| value.to_str()) == Some(name) {
            out.push(path);
        }
    }
    Ok(())
}

fn find_missing_configs(root: &Path) -> Result<Vec<Finding>, CheckError> {
    let mut manifests = Vec::new();
    collect_named_files(&root.join("crates"), "Cargo.toml", &mut manifests)?;
    manifests.sort();
    let mut findings = Vec::new();
    for manifest in manifests {
        let crate_dir = manifest.parent().unwrap_or(Path::new(""));
        if !crate_dir.join("clippy.toml").is_file() {
            let expected = relative_path(root, &crate_dir.join("clippy.toml"));
            findings.push(Finding {
                severity: Severity::Error,
                rule: "clippy-missing",
                file: expected,
                line: None,
                message: "add a clippy.toml next to this crate's Cargo.toml".to_owned(),
            });
        }
    }
    Ok(findings)
}

fn read_entries(dir: &Path) -> Result<fs::ReadDir, CheckError> {
    fs::read_dir(dir).map_err(|source| CheckError::Read {
        path: dir.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests;
