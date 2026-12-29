//! Applies the layer rules to the dependencies of one package.

use crate::report_finding::{Finding, Severity};

use super::find_line::find_line;
use super::read_config::LayersConfig;
use super::read_metadata::{DependencyInfo, PackageInfo, WorkspaceInfo};

pub(super) fn check_package(
    package: &PackageInfo,
    config: &LayersConfig,
    workspace: &WorkspaceInfo,
) -> Vec<Finding> {
    let inspector = Inspector {
        package,
        config,
        workspace,
    };
    let mut findings = Vec::new();
    if !config.packages.contains_key(&package.name) {
        findings.push(inspector.finding(
            "unknown-package",
            None,
            format!(
                "workspace package `{}` is missing from quality/layers.toml",
                package.name
            ),
        ));
    }
    for dependency in &package.dependencies {
        findings.extend(inspector.check_dependency(dependency));
    }
    findings
}

struct Inspector<'a> {
    package: &'a PackageInfo,
    config: &'a LayersConfig,
    workspace: &'a WorkspaceInfo,
}

impl Inspector<'_> {
    fn check_dependency(&self, dependency: &DependencyInfo) -> Vec<Finding> {
        let line = find_line(&self.package.manifest_text, dependency.alias());
        let mut findings = Vec::new();
        if self.workspace.contains_package(&dependency.name) {
            if let Some(finding) = self.check_internal(dependency, line) {
                findings.push(finding);
            }
        } else {
            findings.extend(self.check_external_rules(dependency, line));
        }
        if let Some(finding) = self.check_foreign_path(dependency, line) {
            findings.push(finding);
        }
        findings
    }

    fn check_external_rules(
        &self,
        dependency: &DependencyInfo,
        line: Option<usize>,
    ) -> Vec<Finding> {
        let mut findings = Vec::new();
        if let Some(finding) = self.check_restricted(dependency, line) {
            findings.push(finding);
        }
        if let Some(finding) = self.check_closed_list(dependency, line) {
            findings.push(finding);
        }
        findings
    }

    fn check_internal(&self, dependency: &DependencyInfo, line: Option<usize>) -> Option<Finding> {
        let entry = self.config.packages.get(&self.package.name)?;
        if entry
            .internal
            .iter()
            .any(|allowed| allowed == &dependency.name)
        {
            return None;
        }
        Some(self.finding(
            "layer-dependency",
            line,
            format!(
                "`{}` may not depend on workspace package `{}`; see the layer table in ARCHITECTURE.md",
                self.package.name, dependency.name
            ),
        ))
    }

    fn check_restricted(
        &self,
        dependency: &DependencyInfo,
        line: Option<usize>,
    ) -> Option<Finding> {
        let users = self.config.restricted.get(&dependency.name)?;
        if users.iter().any(|user| user == &self.package.name) {
            return None;
        }
        Some(self.finding(
            "restricted-crate",
            line,
            format!(
                "`{}` may only be used directly by {}; found it in `{}`",
                dependency.name,
                users.join(", "),
                self.package.name
            ),
        ))
    }

    fn check_closed_list(
        &self,
        dependency: &DependencyInfo,
        line: Option<usize>,
    ) -> Option<Finding> {
        let entry = self.config.packages.get(&self.package.name)?;
        let allowed = entry.external.as_ref()?;
        if allowed.iter().any(|name| name == &dependency.name) {
            return None;
        }
        if dependency.is_dev
            && entry
                .dev_external
                .iter()
                .any(|name| name == &dependency.name)
        {
            return None;
        }
        Some(self.finding(
            "external-crate",
            line,
            format!(
                "`{}` is not in the closed external list for `{}`; change quality/layers.toml only if ARCHITECTURE.md allows it",
                dependency.name, self.package.name
            ),
        ))
    }

    fn check_foreign_path(
        &self,
        dependency: &DependencyInfo,
        line: Option<usize>,
    ) -> Option<Finding> {
        let path = dependency.path.as_ref()?;
        if path.starts_with(&self.workspace.root) {
            return None;
        }
        Some(self.finding(
            "foreign-path",
            line,
            format!(
                "path dependency `{}` points outside the workspace root at {}; the frozen old code must not be imported",
                dependency.name,
                path.display()
            ),
        ))
    }

    fn finding(&self, rule: &'static str, line: Option<usize>, message: String) -> Finding {
        Finding {
            severity: Severity::Error,
            rule,
            file: self.package.relative_manifest.clone(),
            line,
            message,
        }
    }
}
