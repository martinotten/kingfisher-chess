//! Reads `quality/modules.toml` into the register used by the checks.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::report_finding::CheckError;

/// The register in `quality/modules.toml`.
#[derive(Clone, Debug)]
pub(crate) struct Config {
    pub(crate) verbs: BTreeSet<String>,
    pub(crate) forbidden: BTreeSet<String>,
    pub(crate) roles: BTreeSet<String>,
    pub(crate) shared: Vec<SharedEntry>,
    pub(crate) composer: Vec<ComposerEntry>,
}

/// A registered shared module.
#[derive(Clone, Debug)]
pub(crate) struct SharedEntry {
    pub(crate) module: String,
    pub(crate) rule: String,
    pub(crate) users: Vec<String>,
    pub(crate) line: Option<usize>,
}

/// A registered composer module.
#[derive(Clone, Debug)]
pub(crate) struct ComposerEntry {
    pub(crate) module: String,
    pub(crate) reason: String,
    pub(crate) line: Option<usize>,
}

/// What kind a top-level module has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModuleKind {
    /// A flow, the default.
    Flow,
    /// A registered shared module.
    Shared,
    /// A registered composer.
    Composer,
}

impl Config {
    /// Looks up whether a top-level module is registered as shared.
    pub(crate) fn is_shared(&self, crate_short: &str, module: &str) -> bool {
        let full = format!("{crate_short}::{module}");
        self.shared.iter().any(|entry| entry.module == full)
    }

    /// Looks up whether a top-level module is registered as a composer.
    pub(crate) fn is_composer(&self, crate_short: &str, module: &str) -> bool {
        let full = format!("{crate_short}::{module}");
        self.composer.iter().any(|entry| entry.module == full)
    }

    /// The kind of a top-level module.
    pub(crate) fn kind(&self, crate_short: &str, module: &str) -> ModuleKind {
        if self.is_composer(crate_short, module) {
            ModuleKind::Composer
        } else if self.is_shared(crate_short, module) {
            ModuleKind::Shared
        } else {
            ModuleKind::Flow
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    verbs: Vec<String>,
    forbidden: Vec<String>,
    #[serde(default)]
    roles: Vec<String>,
    #[serde(default)]
    shared: Vec<RawShared>,
    #[serde(default)]
    composer: Vec<RawComposer>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawShared {
    module: String,
    #[serde(default)]
    rule: String,
    #[serde(default)]
    users: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawComposer {
    module: String,
    #[serde(default)]
    reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Shared,
    Composer,
}

/// Reads and parses the module register below the workspace root.
pub(crate) fn read_register(root: &Path) -> Result<Config, CheckError> {
    let rel = PathBuf::from("quality/modules.toml");
    let path = root.join(&rel);
    let text = fs::read_to_string(&path).map_err(|source| CheckError::Read {
        path: path.clone(),
        source,
    })?;
    let raw: RawConfig = toml::from_str(&text).map_err(|error| CheckError::Parse {
        path,
        message: error.to_string(),
    })?;
    let shared_lines = module_lines(&text, Section::Shared);
    let composer_lines = module_lines(&text, Section::Composer);
    Ok(build_config(raw, &shared_lines, &composer_lines))
}

fn build_config(raw: RawConfig, shared_lines: &[usize], composer_lines: &[usize]) -> Config {
    Config {
        verbs: raw.verbs.into_iter().collect::<BTreeSet<_>>(),
        forbidden: raw.forbidden.into_iter().collect::<BTreeSet<_>>(),
        roles: raw.roles.into_iter().collect::<BTreeSet<_>>(),
        shared: build_shared(raw.shared, shared_lines),
        composer: build_composer(raw.composer, composer_lines),
    }
}

fn build_shared(entries: Vec<RawShared>, lines: &[usize]) -> Vec<SharedEntry> {
    entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| SharedEntry {
            module: entry.module,
            rule: entry.rule,
            users: entry.users,
            line: lines.get(index).copied(),
        })
        .collect()
}

fn build_composer(entries: Vec<RawComposer>, lines: &[usize]) -> Vec<ComposerEntry> {
    entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| ComposerEntry {
            module: entry.module,
            reason: entry.reason,
            line: lines.get(index).copied(),
        })
        .collect()
}

fn module_lines(text: &str, wanted: Section) -> Vec<usize> {
    let mut lines = Vec::new();
    let mut section = None;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        section = update_section(trimmed, section);
        if section == Some(wanted) && is_module_line(trimmed) {
            lines.push(index + 1);
        }
    }
    lines
}

fn update_section(trimmed: &str, current: Option<Section>) -> Option<Section> {
    if trimmed == "[[shared]]" {
        Some(Section::Shared)
    } else if trimmed == "[[composer]]" {
        Some(Section::Composer)
    } else {
        current
    }
}

fn is_module_line(trimmed: &str) -> bool {
    !trimmed.starts_with('#')
        && trimmed.starts_with("module")
        && trimmed.split('=').next().map(str::trim) == Some("module")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_lines_tracks_sections_and_ignores_comments_and_noise() {
        let text = "# comment\n[[composer]]\nmodule = \"ui::find_settings\"\nreason = \"x\"\n\n[[shared]]\n# module = \"no\"\nmodule = \"app::run_jobs\"\nrule = \"x\"\n";
        assert_eq!(module_lines(text, Section::Shared), vec![8]);
        assert_eq!(module_lines(text, Section::Composer), vec![3]);
    }

    #[test]
    fn sections_change_only_on_array_table_headers() {
        assert_eq!(update_section("[[shared]]", None), Some(Section::Shared));
        assert_eq!(
            update_section("[[composer]]", Some(Section::Shared)),
            Some(Section::Composer)
        );
        assert_eq!(
            update_section("rule = \"x\"", Some(Section::Composer)),
            Some(Section::Composer)
        );
    }

    #[test]
    fn module_lines_match_only_module_assignments() {
        assert!(is_module_line("module = \"app::run_jobs\""));
        assert!(!is_module_line("# module = \"app::run_jobs\""));
        assert!(!is_module_line("modulex = \"app::run_jobs\""));
        assert!(!is_module_line("rule = \"x\""));
    }
}
