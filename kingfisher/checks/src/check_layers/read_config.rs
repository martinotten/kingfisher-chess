//! Reads and parses `quality/layers.toml`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::report_finding::CheckError;

/// The whole layer configuration.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LayersConfig {
    /// One entry per workspace package.
    pub(super) packages: BTreeMap<String, PackageRule>,
    /// External crate to the workspace packages that may use it directly.
    #[serde(default)]
    pub(super) restricted: BTreeMap<String, Vec<String>>,
}

/// The rules for one workspace package.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PackageRule {
    /// Workspace packages this package may depend on.
    #[serde(default)]
    pub(super) internal: Vec<String>,
    /// Closed list of normal and build external crates, or `None` for no limit.
    #[serde(default)]
    pub(super) external: Option<Vec<String>>,
    /// Extra external crates allowed only as dev-dependencies.
    #[serde(default, rename = "dev-external")]
    pub(super) dev_external: Vec<String>,
}

pub(super) fn read_config(root: &Path) -> Result<LayersConfig, CheckError> {
    let path = root.join("quality/layers.toml");
    let text = std::fs::read_to_string(&path).map_err(|source| CheckError::Read {
        path: path.clone(),
        source,
    })?;
    toml::from_str(&text).map_err(|error| CheckError::Parse {
        path,
        message: error.to_string(),
    })
}
