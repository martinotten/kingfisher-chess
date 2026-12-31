use std::fs;

use super::*;
use crate::report_finding::{CheckError, Severity};

const ROOT: &str = "cognitive-complexity-threshold = 10\nallow-unwrap-in-tests = true\n";

fn check(files: &[(&str, &str)]) -> Vec<Finding> {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("crates")).unwrap();
    for (path, content) in files {
        let full = dir.path().join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, content).unwrap();
    }
    check_clippy_files(dir.path()).unwrap()
}

#[test]
fn a_layer_config_with_the_root_keys_and_allowed_extras_is_accepted() {
    let layer = "cognitive-complexity-threshold = 10\n\
allow-unwrap-in-tests = true\n\
disallowed-methods = []\n\
disallowed-types = []\n\
disallowed-macros = []\n";
    let findings = check(&[
        ("clippy.toml", ROOT),
        ("crates/domain/Cargo.toml", "[package]\nname = \"d\"\n"),
        ("crates/domain/clippy.toml", layer),
    ]);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn a_missing_root_key_is_reported() {
    let findings = check(&[
        ("clippy.toml", ROOT),
        ("crates/domain/Cargo.toml", "[package]\nname = \"d\"\n"),
        (
            "crates/domain/clippy.toml",
            "cognitive-complexity-threshold = 10\n",
        ),
    ]);
    assert_eq!(findings.len(), 1, "{findings:#?}");
    let finding = findings.first().unwrap();
    assert_eq!(finding.rule, "clippy-limits");
    assert_eq!(finding.severity, Severity::Error);
    assert_eq!(
        finding.file,
        std::path::PathBuf::from("crates/domain/clippy.toml")
    );
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("allow-unwrap-in-tests"));
}

#[test]
fn a_changed_root_value_is_reported_at_the_key_line() {
    let layer = "cognitive-complexity-threshold = 12\nallow-unwrap-in-tests = true\n";
    let findings = check(&[
        ("clippy.toml", ROOT),
        ("crates/domain/Cargo.toml", "[package]\nname = \"d\"\n"),
        ("crates/domain/clippy.toml", layer),
    ]);
    assert_eq!(findings.len(), 1, "{findings:#?}");
    let finding = findings.first().unwrap();
    assert_eq!(finding.rule, "clippy-limits");
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("cognitive-complexity-threshold"));
}

#[test]
fn an_extra_key_is_rejected_unless_it_is_a_disallowed_list() {
    let bad = "cognitive-complexity-threshold = 10\n\
allow-unwrap-in-tests = true\n\
too-many-lines-threshold = 50\n";
    let good = "cognitive-complexity-threshold = 10\n\
allow-unwrap-in-tests = true\n\
disallowed-macros = []\n";
    let findings = check(&[
        ("clippy.toml", ROOT),
        ("crates/bad/Cargo.toml", "[package]\nname = \"b\"\n"),
        ("crates/bad/clippy.toml", bad),
        ("crates/good/Cargo.toml", "[package]\nname = \"g\"\n"),
        ("crates/good/clippy.toml", good),
    ]);
    assert_eq!(findings.len(), 1, "{findings:#?}");
    let finding = findings.first().unwrap();
    assert_eq!(finding.rule, "clippy-limits");
    assert_eq!(
        finding.file,
        std::path::PathBuf::from("crates/bad/clippy.toml")
    );
    assert_eq!(finding.line, Some(3));
    assert!(finding.message.contains("too-many-lines-threshold"));
}

#[test]
fn a_crate_without_a_clippy_file_is_reported() {
    let findings = check(&[
        ("clippy.toml", ROOT),
        ("crates/domain/Cargo.toml", "[package]\nname = \"d\"\n"),
        (
            "crates/adapters/engine/Cargo.toml",
            "[package]\nname = \"e\"\n",
        ),
        (
            "crates/adapters/engine/clippy.toml",
            "cognitive-complexity-threshold = 10\nallow-unwrap-in-tests = true\n",
        ),
    ]);
    assert_eq!(findings.len(), 1, "{findings:#?}");
    let finding = findings.first().unwrap();
    assert_eq!(finding.rule, "clippy-missing");
    assert_eq!(finding.severity, Severity::Error);
    assert_eq!(
        finding.file,
        std::path::PathBuf::from("crates/domain/clippy.toml")
    );
    assert_eq!(finding.line, None);
}

#[test]
fn a_workspace_without_crate_manifests_needs_no_missing_config_findings() {
    assert!(check(&[("clippy.toml", ROOT)]).is_empty());
}

#[test]
fn a_workspace_without_a_crates_folder_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("clippy.toml"), ROOT).unwrap();
    assert!(matches!(
        check_clippy_files(dir.path()),
        Err(CheckError::Read { .. })
    ));
}

#[test]
fn target_directories_are_ignored() {
    let layer = "cognitive-complexity-threshold = 10\nallow-unwrap-in-tests = true\n";
    let findings = check(&[
        ("clippy.toml", ROOT),
        ("crates/target/Cargo.toml", "[package]\nname = \"t\"\n"),
        ("crates/target/clippy.toml", "not valid toml = ["),
        ("crates/domain/Cargo.toml", "[package]\nname = \"d\"\n"),
        ("crates/domain/clippy.toml", layer),
        (
            "crates/domain/target/Cargo.toml",
            "[package]\nname = \"nested\"\n",
        ),
        ("crates/domain/target/clippy.toml", "also not valid = ["),
    ]);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn malformed_and_missing_configs_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        check_clippy_files(dir.path()),
        Err(CheckError::Read { .. })
    ));
    fs::write(dir.path().join("clippy.toml"), ROOT).unwrap();
    let crate_dir = dir.path().join("crates/domain");
    fs::create_dir_all(&crate_dir).unwrap();
    fs::write(crate_dir.join("Cargo.toml"), "[package]\nname = \"d\"\n").unwrap();
    fs::write(crate_dir.join("clippy.toml"), "not valid = [").unwrap();
    assert!(matches!(
        check_clippy_files(dir.path()),
        Err(CheckError::Parse { .. })
    ));
}
