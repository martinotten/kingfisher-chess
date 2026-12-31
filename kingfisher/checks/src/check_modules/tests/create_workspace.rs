//! Helpers that build small temporary workspaces for the module checks.

use std::fs;
use std::path::Path;

use tempfile::TempDir;

use crate::check_modules::check_modules;
use crate::check_modules::read_modules::CRATES;
use crate::report_finding::Finding;

const BASE_CONFIG: &str = r#"verbs = [
    "analyse", "apply", "cancel", "check", "choose", "close", "count", "create",
    "do", "edit", "filter", "find", "format", "handle", "import", "judge", "list",
    "load", "manage", "move", "open", "perform", "play", "process", "query",
    "read", "render", "report", "run", "save", "search", "show", "start",
    "stop", "store", "validate", "verify",
]
forbidden = [
    "utils", "util", "misc", "tools", "helpers", "common", "shared",
    "base", "core", "models", "types", "prelude", "model", "type", "helper",
    "tool", "constants", "consts", "globals", "manager", "handler", "service",
    "services",
]
roles = ["port", "error", "tests"]
"#;

/// Creates an empty workspace with the default module register.
pub(crate) fn workspace() -> TempDir {
    workspace_with("")
}

/// Creates an empty workspace with extra TOML appended to the register.
pub(crate) fn workspace_with(extra: &str) -> TempDir {
    let dir = tempfile::tempdir().expect("temp workspace");
    write_file(dir.path(), "quality/modules.toml", &config_text(extra));
    for spec in &CRATES {
        write_file(
            dir.path(),
            &format!("{}/src/lib.rs", spec.folder),
            "//! Crate.
",
        );
    }
    dir
}

/// Builds the default register with extra entries appended.
pub(crate) fn config_text(extra: &str) -> String {
    format!("{BASE_CONFIG}\n{extra}\n")
}

/// Writes a file below the workspace root, creating folders as needed.
pub(crate) fn write_file(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent folder");
    }
    fs::write(path, content).expect("write workspace file");
}

/// Writes a file below a crate's `src` folder.
pub(crate) fn write_crate_file(root: &Path, crate_folder: &str, rel: &str, content: &str) {
    write_file(root, &format!("{crate_folder}/src/{rel}"), content);
}

/// Runs the module check on a temporary workspace.
pub(crate) fn check(root: &Path) -> Vec<Finding> {
    check_modules(root).expect("check modules")
}

/// Returns the 1-based line of a text fragment in the module register.
pub(crate) fn line_of(root: &Path, needle: &str) -> usize {
    let text = fs::read_to_string(root.join("quality/modules.toml")).expect("read register");
    text.lines()
        .position(|line| line.contains(needle))
        .expect("register line")
        + 1
}

/// Returns all findings with a given rule.
pub(crate) fn with_rule<'a>(findings: &'a [Finding], rule: &str) -> Vec<&'a Finding> {
    findings
        .iter()
        .filter(|finding| finding.rule == rule)
        .collect()
}

/// Returns the single finding with a given rule, or fails the test.
pub(crate) fn single<'a>(findings: &'a [Finding], rule: &str) -> &'a Finding {
    let found = with_rule(findings, rule);
    assert_eq!(
        found.len(),
        1,
        "expected one `{rule}` finding: {findings:#?}"
    );
    found.into_iter().next().expect("one finding")
}
