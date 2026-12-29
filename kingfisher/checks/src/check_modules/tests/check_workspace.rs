//! Tests that run the check on the whole real workspace and for determinism.

use std::path::Path;

use crate::check_modules::check_modules;

use super::create_workspace::{check, workspace, write_crate_file};

#[test]
fn the_real_workspace_has_no_module_findings() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let root = Path::new(manifest).parent().expect("workspace folder");
    let findings = check_modules(root).expect("run check");
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn findings_are_returned_in_a_deterministic_order() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod utils;\nmod thing;\n");
    write_crate_file(root, "crates/app", "utils.rs", "");
    write_crate_file(root, "crates/app", "thing.rs", "");
    let first = check(root);
    let second = check(root);
    assert_eq!(first, second);
    assert_eq!(first.len(), 2);
}
