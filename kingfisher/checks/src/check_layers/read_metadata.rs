//! Asks Cargo for the workspace packages and their dependencies.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use cargo_metadata::{Dependency, DependencyKind, MetadataCommand, Package};

use crate::report_finding::CheckError;

/// What `check_layers` needs from the workspace.
pub(super) struct WorkspaceInfo {
    /// Canonical workspace root, used to judge whether a path leaves it.
    pub(super) root: PathBuf,
    /// Names of all workspace packages.
    pub(super) package_names: BTreeSet<String>,
    /// Workspace packages in a stable order.
    pub(super) packages: Vec<PackageInfo>,
}

/// One workspace package and its parsed dependency list.
pub(super) struct PackageInfo {
    /// Package name from its manifest.
    pub(super) name: String,
    /// Manifest path relative to the workspace root.
    pub(super) relative_manifest: PathBuf,
    /// Manifest text, used to locate dependency lines.
    pub(super) manifest_text: String,
    /// All normal, build and dev dependencies, including target-specific ones.
    pub(super) dependencies: Vec<DependencyInfo>,
}

/// The parts of a dependency needed by the rules.
pub(super) struct DependencyInfo {
    /// Real crate name, even when the dependency is renamed.
    pub(super) name: String,
    /// Name used in the manifest when the dependency is renamed.
    pub(super) rename: Option<String>,
    /// Whether this is a dev-dependency.
    pub(super) is_dev: bool,
    /// Canonical path for path dependencies.
    pub(super) path: Option<PathBuf>,
}

impl DependencyInfo {
    /// The key a dependency is written under in its manifest.
    pub(super) fn alias(&self) -> &str {
        self.rename.as_deref().unwrap_or(&self.name)
    }
}

impl WorkspaceInfo {
    /// Whether `name` is a workspace package.
    pub(super) fn contains_package(&self, name: &str) -> bool {
        self.package_names.contains(name)
    }
}

pub(super) fn read_metadata(root: &Path) -> Result<WorkspaceInfo, CheckError> {
    let root = canonicalize(root)?;
    let metadata = MetadataCommand::new()
        .manifest_path(root.join("Cargo.toml"))
        .no_deps()
        .exec()?;
    let mut package_names = BTreeSet::new();
    let mut packages = Vec::new();
    for package in &metadata.packages {
        package_names.insert(package.name.clone());
        packages.push(read_package(package, &root)?);
    }
    packages.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(WorkspaceInfo {
        root,
        package_names,
        packages,
    })
}

fn read_package(package: &Package, root: &Path) -> Result<PackageInfo, CheckError> {
    let manifest_path = canonicalize(package.manifest_path.as_std_path())?;
    let relative_manifest = manifest_path
        .strip_prefix(root)
        .map_or_else(|_| manifest_path.clone(), Path::to_path_buf);
    let manifest_text = read_manifest(&manifest_path)?;
    let dependencies = package
        .dependencies
        .iter()
        .map(read_dependency)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PackageInfo {
        name: package.name.clone(),
        relative_manifest,
        manifest_text,
        dependencies,
    })
}

fn read_dependency(dependency: &Dependency) -> Result<DependencyInfo, CheckError> {
    let path = match &dependency.path {
        Some(path) => Some(canonicalize(path.as_std_path())?),
        None => None,
    };
    Ok(DependencyInfo {
        name: dependency.name.clone(),
        rename: dependency.rename.clone(),
        is_dev: dependency.kind == DependencyKind::Development,
        path,
    })
}

fn read_manifest(path: &Path) -> Result<String, CheckError> {
    std::fs::read_to_string(path).map_err(|source| read_error(path, source))
}

fn canonicalize(path: &Path) -> Result<PathBuf, CheckError> {
    path.canonicalize()
        .map_err(|source| read_error(path, source))
}

fn read_error(path: &Path, source: std::io::Error) -> CheckError {
    CheckError::Read {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_path_cannot_be_canonicalized() {
        let result = canonicalize(Path::new("/definitely/not/here"));
        assert!(matches!(result, Err(CheckError::Read { .. })));
    }

    #[test]
    fn a_missing_manifest_cannot_be_read() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("Cargo.toml");
        let result = read_manifest(&path);
        assert!(matches!(result, Err(CheckError::Read { .. })));
    }
}
