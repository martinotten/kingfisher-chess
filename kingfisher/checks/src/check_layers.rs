//! Which package may depend on which.

use std::path::{Path, PathBuf};

use crate::report_finding::{CheckError, Finding, Severity};

mod check_package;
mod find_line;
mod read_config;
mod read_metadata;

use check_package::check_package;
use read_config::{LayersConfig, read_config};
use read_metadata::{WorkspaceInfo, read_metadata};

/// Compares every dependency in the workspace with `quality/layers.toml`.
///
/// # Errors
///
/// Returns an error when the workspace cannot be read.
pub fn check_layers(root: &Path) -> Result<Vec<Finding>, CheckError> {
    let config = read_config(root)?;
    let workspace = read_metadata(root)?;
    let mut findings = Vec::new();
    for package in &workspace.packages {
        findings.extend(check_package(package, &config, &workspace));
    }
    findings.extend(check_unknown_entries(&config, &workspace));
    findings.sort_by(compare_findings);
    Ok(findings)
}

fn check_unknown_entries(config: &LayersConfig, workspace: &WorkspaceInfo) -> Vec<Finding> {
    config
        .packages
        .keys()
        .filter(|name| !workspace.package_names.contains(*name))
        .map(|name| Finding {
            severity: Severity::Error,
            rule: "unknown-package",
            file: PathBuf::from("quality/layers.toml"),
            line: None,
            message: format!(
                "quality/layers.toml lists `{name}` but no workspace package has that name"
            ),
        })
        .collect()
}

fn compare_findings(left: &Finding, right: &Finding) -> std::cmp::Ordering {
    left.file
        .cmp(&right.file)
        .then_with(|| left.line.cmp(&right.line))
        .then_with(|| left.rule.cmp(right.rule))
        .then_with(|| left.message.cmp(&right.message))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"
[packages.app]
internal = ["domain"]

[packages.domain]
internal = []
external = ["serde", "thiserror"]
dev-external = ["proptest"]

[restricted]
gpui = ["app"]
duckdb = ["domain"]
"#;

    struct TestWorkspace {
        temp: tempfile::TempDir,
        root: PathBuf,
    }

    impl TestWorkspace {
        fn new(config: &str) -> Self {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("workspace");
            std::fs::create_dir_all(root.join("quality")).unwrap();
            std::fs::write(root.join("quality/layers.toml"), config).unwrap();
            Self { temp, root }
        }

        fn write(&self, relative: &str, content: &str) {
            let path = self.root.join(relative);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, content).unwrap();
        }

        fn workspace(&self, members: &[&str]) {
            let list = members
                .iter()
                .map(|member| format!("\"{member}\""))
                .collect::<Vec<_>>()
                .join(", ");
            self.write(
                "Cargo.toml",
                &format!(
                    "[workspace]\nresolver = \"2\"\nmembers = [{list}]\nexclude = [\"deps\"]\n"
                ),
            );
        }

        fn add_package(&self, name: &str, extra: &str) {
            let manifest = format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{extra}"
            );
            self.write(&format!("crates/{name}/Cargo.toml"), &manifest);
            self.write(&format!("crates/{name}/src/lib.rs"), "");
        }

        fn add_external(&self, name: &str) {
            let manifest =
                format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
            self.write(&format!("deps/{name}/Cargo.toml"), &manifest);
            self.write(&format!("deps/{name}/src/lib.rs"), "");
        }

        fn add_outside_package(&self, name: &str) -> PathBuf {
            let directory = self.temp.path().join("outside").join(name);
            std::fs::create_dir_all(directory.join("src")).unwrap();
            let manifest =
                format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
            std::fs::write(directory.join("Cargo.toml"), manifest).unwrap();
            std::fs::write(directory.join("src/lib.rs"), "").unwrap();
            directory
        }

        fn check(&self) -> Vec<Finding> {
            check_layers(&self.root).unwrap()
        }
    }

    fn single(findings: &[Finding], rule: &str, file: &str, line: Option<usize>) {
        assert_eq!(findings.len(), 1, "findings: {findings:?}");
        let finding = &findings[0];
        assert_eq!(finding.rule, rule);
        assert_eq!(finding.file, PathBuf::from(file));
        assert_eq!(finding.line, line);
        assert_eq!(finding.severity, Severity::Error);
    }

    #[test]
    fn an_internal_dependency_allowed_by_the_layer_table_passes() {
        let workspace = TestWorkspace::new(CONFIG);
        workspace.workspace(&["crates/app", "crates/domain"]);
        workspace.add_package("app", "[dependencies]\ndomain = { path = \"../domain\" }\n");
        workspace.add_package("domain", "");
        assert_eq!(workspace.check(), Vec::new());
    }

    #[test]
    fn an_internal_dependency_outside_the_layer_table_is_reported_with_its_line() {
        let config = "[packages.app]\ninternal = []\n[packages.domain]\ninternal = []\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app", "crates/domain"]);
        workspace.add_package("app", "[dependencies]\ndomain = { path = \"../domain\" }\n");
        workspace.add_package("domain", "");
        single(
            &workspace.check(),
            "layer-dependency",
            "crates/app/Cargo.toml",
            Some(6),
        );
    }

    #[test]
    fn dev_and_build_internal_dependencies_are_checked_too() {
        let config = "[packages.app]\ninternal = [\"domain\"]\n\n[packages.domain]\ninternal = []\n\n[packages.ui]\ninternal = []\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app", "crates/domain", "crates/ui"]);
        workspace.add_package(
            "app",
            "[dev-dependencies]\ndomain = { path = \"../domain\" }\n\
             [build-dependencies]\nui = { path = \"../ui\" }\n",
        );
        workspace.add_package("domain", "");
        workspace.add_package("ui", "");
        let findings = workspace.check();
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule, "layer-dependency");
        assert_eq!(findings[0].line, Some(8));
    }

    #[test]
    fn several_findings_are_reported_in_a_stable_order() {
        let config = "[packages.app]\ninternal = []\n[packages.domain]\ninternal = []\n[packages.ui]\ninternal = []\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app", "crates/domain", "crates/ui"]);
        workspace.add_package(
            "app",
            "[dependencies]\nui = { path = \"../ui\" }\ndomain = { path = \"../domain\" }\n",
        );
        workspace.add_package("domain", "");
        workspace.add_package("ui", "");
        let findings = workspace.check();
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].line, Some(6));
        assert_eq!(findings[1].line, Some(7));
    }

    #[test]
    fn a_key_outside_a_dependency_table_is_not_the_dependency_line() {
        let config = "[packages.app]\ninternal = []\n\n[restricted]\ngpui = [\"domain\"]\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app"]);
        workspace.add_package(
            "app",
            "[features]\ngpui = []\n[dependencies]\ngpui = { path = \"../../deps/gpui\" }\n",
        );
        workspace.add_external("gpui");
        single(
            &workspace.check(),
            "restricted-crate",
            "crates/app/Cargo.toml",
            Some(8),
        );
    }

    #[test]
    fn a_table_style_dependency_has_no_line_number() {
        let config = "[packages.app]\ninternal = []\n\n[restricted]\ngpui = [\"domain\"]\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app"]);
        workspace.add_package("app", "[dependencies.gpui]\npath = \"../../deps/gpui\"\n");
        workspace.add_external("gpui");
        single(
            &workspace.check(),
            "restricted-crate",
            "crates/app/Cargo.toml",
            None,
        );
    }

    #[test]
    fn a_workspace_inherited_dependency_line_is_found() {
        let config = "[packages.app]\ninternal = []\n[packages.domain]\ninternal = []\n";
        let workspace = TestWorkspace::new(config);
        workspace.write(
            "Cargo.toml",
            "[workspace]\nresolver = \"2\"\nmembers = [\"crates/app\", \"crates/domain\"]\n\
             [workspace.dependencies]\ndomain = { path = \"crates/domain\" }\n",
        );
        workspace.add_package("domain", "");
        workspace.add_package("app", "[dependencies]\ndomain.workspace = true\n");
        single(
            &workspace.check(),
            "layer-dependency",
            "crates/app/Cargo.toml",
            Some(6),
        );
    }

    #[test]
    fn a_restricted_crate_used_by_another_package_is_reported() {
        let config = "[packages.domain]\ninternal = []\n\n[restricted]\ngpui = [\"app\"]\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/domain"]);
        workspace.add_package(
            "domain",
            "[dependencies]\ngpui = { path = \"../../deps/gpui\" }\n",
        );
        workspace.add_external("gpui");
        single(
            &workspace.check(),
            "restricted-crate",
            "crates/domain/Cargo.toml",
            Some(6),
        );
    }

    #[test]
    fn a_restricted_crate_in_an_allowed_package_passes() {
        let config = "[packages.app]\ninternal = []\n\n[restricted]\ngpui = [\"app\"]\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app"]);
        workspace.add_package(
            "app",
            "[dependencies]\ngpui = { path = \"../../deps/gpui\" }\n",
        );
        workspace.add_external("gpui");
        assert_eq!(workspace.check(), Vec::new());
    }

    #[test]
    fn a_renamed_restricted_crate_is_caught_under_its_real_name() {
        let config = "[packages.app]\ninternal = []\n\n[restricted]\nduckdb = [\"domain\"]\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app"]);
        workspace.add_package(
            "app",
            "[dependencies]\ndatabase = { package = \"duckdb\", path = \"../../deps/duckdb\" }\n",
        );
        workspace.add_external("duckdb");
        single(
            &workspace.check(),
            "restricted-crate",
            "crates/app/Cargo.toml",
            Some(6),
        );
    }

    #[test]
    fn a_target_specific_restricted_crate_is_caught() {
        let config = "[packages.domain]\ninternal = []\n\n[restricted]\ngpui = [\"app\"]\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/domain"]);
        workspace.add_package(
            "domain",
            "[target.'cfg(unix)'.dependencies]\ngpui = { path = \"../../deps/gpui\" }\n",
        );
        workspace.add_external("gpui");
        single(
            &workspace.check(),
            "restricted-crate",
            "crates/domain/Cargo.toml",
            Some(6),
        );
    }

    #[test]
    fn an_external_crate_outside_the_closed_list_is_reported() {
        let config = "[packages.domain]\ninternal = []\nexternal = [\"serde\"]\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/domain"]);
        workspace.add_package(
            "domain",
            "[dependencies]\nreqwest = { path = \"../../deps/reqwest\" }\n",
        );
        workspace.add_external("reqwest");
        single(
            &workspace.check(),
            "external-crate",
            "crates/domain/Cargo.toml",
            Some(6),
        );
    }

    #[test]
    fn a_closed_list_package_accepts_its_listed_normal_and_dev_crates() {
        let config = "[packages.domain]\ninternal = []\nexternal = [\"serde\"]\ndev-external = [\"proptest\"]\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/domain"]);
        workspace.add_package(
            "domain",
            "[dependencies]\nserde = { path = \"../../deps/serde\" }\n\
             [dev-dependencies]\nproptest = { path = \"../../deps/proptest\" }\n",
        );
        workspace.add_external("serde");
        workspace.add_external("proptest");
        assert_eq!(workspace.check(), Vec::new());
    }

    #[test]
    fn a_dev_only_external_crate_is_not_allowed_as_a_normal_dependency() {
        let config = "[packages.domain]\ninternal = []\nexternal = [\"serde\"]\ndev-external = [\"proptest\"]\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/domain"]);
        workspace.add_package(
            "domain",
            "[dependencies]\nproptest = { path = \"../../deps/proptest\" }\n",
        );
        workspace.add_external("proptest");
        single(
            &workspace.check(),
            "external-crate",
            "crates/domain/Cargo.toml",
            Some(6),
        );
    }

    #[test]
    fn a_package_without_an_external_list_is_unrestricted_except_for_restricted_crates() {
        let config = "[packages.app]\ninternal = []\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app"]);
        workspace.add_package(
            "app",
            "[dependencies]\nanything = { path = \"../../deps/anything\" }\n",
        );
        workspace.add_external("anything");
        assert_eq!(workspace.check(), Vec::new());
    }

    #[test]
    fn a_workspace_package_missing_from_the_file_is_reported() {
        let config = "[packages.app]\ninternal = []\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app", "crates/domain"]);
        workspace.add_package("app", "");
        workspace.add_package("domain", "");
        single(
            &workspace.check(),
            "unknown-package",
            "crates/domain/Cargo.toml",
            None,
        );
    }

    #[test]
    fn an_entry_without_a_workspace_package_is_reported() {
        let config = "[packages.app]\ninternal = []\n\n[packages.ghost]\ninternal = []\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app"]);
        workspace.add_package("app", "");
        single(
            &workspace.check(),
            "unknown-package",
            "quality/layers.toml",
            None,
        );
    }

    #[test]
    fn a_path_dependency_outside_the_workspace_root_is_reported() {
        let config = "[packages.app]\ninternal = []\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app"]);
        let outside = workspace.add_outside_package("old");
        let dependency = format!(
            "[dependencies]\nold = {{ path = \"{}\" }}\n",
            outside.display()
        );
        workspace.add_package("app", &dependency);
        single(
            &workspace.check(),
            "foreign-path",
            "crates/app/Cargo.toml",
            Some(6),
        );
    }

    #[test]
    fn a_path_dependency_inside_the_workspace_root_is_not_foreign() {
        let config = "[packages.app]\ninternal = []\n";
        let workspace = TestWorkspace::new(config);
        workspace.workspace(&["crates/app"]);
        workspace.add_package(
            "app",
            "[dependencies]\nserde = { path = \"../../deps/serde\" }\n",
        );
        workspace.add_external("serde");
        assert_eq!(workspace.check(), Vec::new());
    }

    #[test]
    fn a_typo_in_the_layers_file_is_a_parse_error() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(temp.path().join("quality")).unwrap();
        std::fs::write(
            temp.path().join("quality/layers.toml"),
            "[packages.app]\ninternal = []\nextrenal = []\n",
        )
        .unwrap();
        let result = check_layers(temp.path());
        assert!(matches!(result, Err(CheckError::Parse { .. })));
    }

    #[test]
    fn a_missing_layers_file_is_a_read_error() {
        let temp = tempfile::tempdir().unwrap();
        let result = check_layers(temp.path());
        assert!(matches!(result, Err(CheckError::Read { .. })));
    }

    #[test]
    fn the_real_workspace_respects_its_layers() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let findings = check_layers(&root).unwrap();
        assert_eq!(findings, Vec::new());
    }
}
