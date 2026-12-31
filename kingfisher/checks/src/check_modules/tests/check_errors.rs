//! Tests for errors the check reports while reading the workspace.

use std::path::Path;

use crate::check_modules::check_modules;
use crate::report_finding::CheckError;

use super::create_workspace::{workspace, workspace_with, write_crate_file, write_file};

#[test]
fn a_missing_register_is_a_read_error() {
    let dir = tempfile::tempdir().expect("temp workspace");
    let error = check_modules(dir.path()).expect_err("missing register");
    assert!(matches!(error, CheckError::Read { .. }));
}

#[test]
fn a_malformed_register_is_a_parse_error() {
    let dir = tempfile::tempdir().expect("temp workspace");
    write_file(dir.path(), "quality/modules.toml", "verbs = [");
    let error = check_modules(dir.path()).expect_err("malformed toml");
    assert!(matches!(error, CheckError::Parse { .. }));
}

#[test]
fn an_unknown_register_key_is_a_parse_error() {
    let dir = workspace_with("extra = 1");
    let error = check_modules(dir.path()).expect_err("unknown key");
    assert!(matches!(error, CheckError::Parse { .. }));
}

#[test]
fn a_malformed_rust_file_is_a_parse_error() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(root, "crates/app", "find_games.rs", "pub fn broken( {");
    let error = check_modules(root).expect_err("malformed rust");
    assert!(matches!(error, CheckError::Parse { .. }));
}

#[cfg(unix)]
#[test]
fn an_unreadable_rust_file_is_a_read_error() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    let link = root.join("crates/app/src/find_games.rs");
    std::os::unix::fs::symlink(Path::new("/nonexistent/kingfisher"), &link).expect("symlink");
    let error = check_modules(root).expect_err("unreadable rust");
    assert!(matches!(error, CheckError::Read { .. }));
}
