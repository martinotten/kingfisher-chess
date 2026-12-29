//! Tests for ways around the module import and file placement rules.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::create_workspace::{
    check, single, with_rule, workspace, workspace_with, write_crate_file, write_file,
};

#[test]
fn aliases_for_the_own_crate_root_are_reported() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(root, "crates/app", "save_game.rs", "pub struct Saved;\n");
    let code = [
        "use crate as root;",
        "use super as root2;",
        "use crate::{self as root3};",
        "fn a(_: root::save_game::Saved) {}",
        "fn b(_: root2::save_game::Saved) {}",
        "fn c(_: root3::save_game::Saved) {}",
        "pub(crate) struct Local;",
        "pub(in crate) struct Other;",
    ]
    .join("\n");
    write_crate_file(root, "crates/app", "find_games.rs", &code);
    let findings = check(root);
    let imports = with_rule(&findings, "flow-import");
    assert_eq!(imports.len(), 3, "{findings:#?}");
    let lines: BTreeSet<usize> = imports.iter().filter_map(|finding| finding.line).collect();
    assert_eq!(lines, BTreeSet::from([1, 2, 3]));
    assert!(
        imports
            .iter()
            .all(|finding| finding.message.contains("crate root"))
    );
}

#[test]
fn extern_crate_workspace_libraries_are_reported_but_other_crates_are_fine() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    let code = [
        "extern crate kingfisher_domain as db;",
        "extern crate kingfisher_app as own;",
        "extern crate kingfisher_ui as ui;",
        "extern crate serde as s;",
    ]
    .join("\n");
    write_crate_file(root, "crates/app", "find_games.rs", &code);
    let findings = check(root);
    let imports = with_rule(&findings, "flow-import");
    assert_eq!(imports.len(), 3, "{findings:#?}");
    let lines: BTreeSet<usize> = imports.iter().filter_map(|finding| finding.line).collect();
    assert_eq!(lines, BTreeSet::from([1, 2, 3]));
}

#[test]
fn paths_inside_attributes_and_attribute_strings_are_reported() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(root, "crates/app", "save_game.rs", "pub struct Saved;\n");
    let code = [
        "#[derive(serde::Serialize)]",
        "struct A {",
        "    #[serde(with = \"crate::save_game\")]",
        "    b: u8,",
        "}",
        "#[serde(with = \"super::save_game\")]",
        "struct B;",
        "#[serde(with = \"self::helper\")]",
        "struct C;",
        "#[serde(with = \"kingfisher_domain::save_game\")]",
        "struct D;",
        "#[serde(with = \"not a path crate::save_game\")]",
        "struct E;",
        "/// crate::save_game in a doc comment is fine",
        "struct F;",
        "#[my_attr(crate::save_game::Saved)]",
        "struct G;",
        "#[cfg_attr(unix, serde(with = \"crate::save_game\"))]",
        "struct H;",
        "#[serde(with = \"crate::save-game\")]",
        "struct I;",
        "#[serde(with = \"crate::::save_game\")]",
        "struct J;",
    ]
    .join("\n");
    write_crate_file(root, "crates/app", "find_games.rs", &code);
    let findings = check(root);
    let imports = with_rule(&findings, "flow-import");
    let lines: BTreeSet<usize> = imports.iter().filter_map(|finding| finding.line).collect();
    assert_eq!(lines, BTreeSet::from([3, 6, 10, 16, 18]));
    assert_eq!(imports.len(), 5, "{findings:#?}");
}

#[test]
fn path_attributes_on_modules_are_reported() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(root, "crates/app", "save_game.rs", "");
    let code = [
        "#[path = \"save_game.rs\"]",
        "mod load_copy;",
        "#[cfg_attr(unix, path = \"save_game.rs\")]",
        "mod load_other;",
        "#[allow(dead_code)]",
        "mod load_plain;",
        "#[cfg_attr(unix, cfg_attr(target_os = \"linux\", path = \"save_game.rs\"))]",
        "mod load_nested;",
        "#[allow(path = \"save_game.rs\")]",
        "mod load_allowed;",
        "#[cfg_attr(unix, allow(dead_code))]",
        "mod load_cfg_plain;",
    ]
    .join("\n");
    write_crate_file(root, "crates/app", "find_games.rs", &code);
    let findings = check(root);
    let paths = with_rule(&findings, "module-path");
    assert_eq!(paths.len(), 3, "{findings:#?}");
    let lines: BTreeSet<usize> = paths.iter().filter_map(|finding| finding.line).collect();
    assert_eq!(lines, BTreeSet::from([1, 3, 7]));
    assert!(
        paths
            .iter()
            .all(|finding| finding.file == Path::new("crates/app/src/find_games.rs"))
    );
}

#[test]
fn include_macros_are_reported_but_include_str_and_bytes_are_allowed() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    let code = [
        "include!(\"save_game.rs\");",
        "fn a() { include!(\"other.rs\"); }",
        "const X: &str = include_str!(\"data.txt\");",
        "const B: &[u8] = include_bytes!(\"data.bin\");",
    ]
    .join("\n");
    write_crate_file(root, "crates/app", "find_games.rs", &code);
    let findings = check(root);
    let paths = with_rule(&findings, "module-path");
    assert_eq!(paths.len(), 2, "{findings:#?}");
    let lines: BTreeSet<usize> = paths.iter().filter_map(|finding| finding.line).collect();
    assert_eq!(lines, BTreeSet::from([1, 2]));
}

#[test]
fn unknown_folders_below_crates_report_module_crate() {
    let dir = workspace();
    let root = dir.path();
    write_file(
        root,
        "crates/adapters/cloud/Cargo.toml",
        "[package]\nname = \"cloud\"\n",
    );
    write_crate_file(root, "crates/adapters/cloud", "lib.rs", "");
    write_crate_file(root, "crates/adapters/fog", "lib.rs", "");
    let findings = check(root);
    let crates = with_rule(&findings, "module-crate");
    assert_eq!(crates.len(), 2, "{findings:#?}");
    let files: BTreeSet<&Path> = crates
        .iter()
        .map(|finding| finding.file.as_path())
        .collect();
    assert_eq!(
        files,
        BTreeSet::from([
            Path::new("crates/adapters/cloud/Cargo.toml"),
            Path::new("crates/adapters/fog/Cargo.toml"),
        ])
    );
}

#[test]
fn a_known_crate_without_src_is_a_read_error() {
    let dir = workspace();
    let missing = dir.path().join("crates/adapters/sound/src");
    fs::remove_dir_all(&missing).expect("remove sound src");
    let error = crate::check_modules::check_modules(dir.path()).expect_err("missing src");
    assert!(matches!(
        error,
        crate::report_finding::CheckError::Read { .. }
    ));
    assert!(error.to_string().contains("crates/adapters/sound/src"));
}

#[test]
fn only_plain_test_or_all_test_counts_as_test_code() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    let code = [
        "#[cfg(not(test))]",
        "mod find_not_test {",
        "    use super::*;",
        "}",
        "#[cfg(all(test, unix))]",
        "mod tests {",
        "    use super::*;",
        "}",
        "#[cfg(any(test, unix))]",
        "mod find_any {",
        "    use super::*;",
        "}",
    ]
    .join("\n");
    write_crate_file(root, "crates/app", "find_games.rs", &code);
    let findings = check(root);
    let globs = with_rule(&findings, "glob-import");
    let lines: BTreeSet<usize> = globs.iter().filter_map(|finding| finding.line).collect();
    assert_eq!(lines, BTreeSet::from([3, 11]));
    assert_eq!(globs.len(), 2, "{findings:#?}");
}

#[test]
fn new_forbidden_words_and_count_are_enforced() {
    let dir = workspace_with("");
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod count_items;\nmod find_helper;\n",
    );
    write_crate_file(root, "crates/app", "count_items.rs", "");
    write_crate_file(root, "crates/app", "find_helper.rs", "");
    let findings = check(root);
    let finding = single(&findings, "module-name");
    assert!(finding.message.contains("helper"));
}

#[test]
fn cfg_all_without_plain_test_is_not_test_code() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    let code = [
        "#[cfg(all(unix))]",
        "mod find_all_unix {",
        "    use super::*;",
        "}",
        "#[cfg(all(test = unix))]",
        "mod find_all_weird {",
        "    use super::*;",
        "}",
    ]
    .join("\n");
    write_crate_file(root, "crates/app", "find_games.rs", &code);
    let findings = check(root);
    let globs = with_rule(&findings, "glob-import");
    let lines: BTreeSet<usize> = globs.iter().filter_map(|finding| finding.line).collect();
    assert_eq!(lines, BTreeSet::from([3, 7]));
    assert_eq!(globs.len(), 2, "{findings:#?}");
}
