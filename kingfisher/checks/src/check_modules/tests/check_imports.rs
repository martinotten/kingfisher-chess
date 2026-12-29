//! Tests for crate roots, glob imports and cross-flow imports.

use std::collections::BTreeSet;
use std::path::Path;

use super::create_workspace::{
    check, single, with_rule, workspace, workspace_with, write_crate_file,
};

#[test]
fn a_lib_rs_rejects_items_reexports_and_inline_mod_bodies() {
    let dir = workspace();
    write_crate_file(
        dir.path(),
        "crates/app",
        "lib.rs",
        "pub use crate::find_games::Thing;\nmod find_games;\nmod save_game {}\n",
    );
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games.rs",
        "pub struct Thing;\n",
    );
    let findings = check(dir.path());
    let roots = with_rule(&findings, "crate-root");
    assert_eq!(roots.len(), 2, "{findings:#?}");
    let lines: BTreeSet<usize> = roots.iter().filter_map(|f| f.line).collect();
    assert_eq!(lines, BTreeSet::from([1, 3]));
    assert!(
        roots
            .iter()
            .all(|f| f.file == Path::new("crates/app/src/lib.rs"))
    );
}

#[test]
fn a_lib_rs_allows_docs_attributes_and_mod_declarations() {
    let dir = workspace();
    write_crate_file(
        dir.path(),
        "crates/app",
        "lib.rs",
        "//! Use cases.\n#![allow(dead_code)]\nmod find_games;\n",
    );
    write_crate_file(dir.path(), "crates/app", "find_games.rs", "");
    let findings = check(dir.path());
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn a_glob_import_from_crate_is_rejected() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games.rs",
        "use crate::find_games::*;\n",
    );
    let findings = check(dir.path());
    let finding = single(&findings, "glob-import");
    assert_eq!(finding.file, Path::new("crates/app/src/find_games.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("crate::..."));
}

#[test]
fn a_glob_import_from_a_workspace_crate_is_rejected() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain::find_games::*;\n",
    );
    write_crate_file(dir.path(), "crates/domain", "lib.rs", "mod find_games;\n");
    write_crate_file(dir.path(), "crates/domain", "find_games.rs", "");
    let findings = check(dir.path());
    let finding = single(&findings, "glob-import");
    assert_eq!(finding.file, Path::new("crates/app/src/find_games.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("kingfisher_domain"));
}

#[test]
fn a_super_glob_is_rejected_outside_tests() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(dir.path(), "crates/app", "find_games.rs", "use super::*;\n");
    let findings = check(dir.path());
    let finding = single(&findings, "glob-import");
    assert_eq!(finding.file, Path::new("crates/app/src/find_games.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("super::*"));
}

#[test]
fn a_super_glob_is_allowed_in_a_cfg_test_module() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games.rs",
        "#[cfg(test)]\nmod tests {\n    use super::*;\n}\n",
    );
    let findings = check(dir.path());
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn a_super_glob_is_allowed_in_a_tests_file() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(dir.path(), "crates/app", "find_games.rs", "mod tests;\n");
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games/tests.rs",
        "use super::*;\n",
    );
    let findings = check(dir.path());
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn a_flow_cannot_import_another_flow_in_the_same_crate() {
    let dir = workspace();
    write_crate_file(
        dir.path(),
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games.rs",
        "use crate::save_game::Thing;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/app",
        "save_game.rs",
        "pub struct Thing;\n",
    );
    let findings = check(dir.path());
    let finding = single(&findings, "flow-import");
    assert_eq!(finding.file, Path::new("crates/app/src/find_games.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("save_game"));
    assert!(finding.message.contains("app::find_games"));
    assert!(finding.message.contains("only shared modules"));
}

#[test]
fn a_flow_may_import_a_shared_module_in_the_same_crate() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n",
    );
    write_crate_file(
        dir.path(),
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\nmod run_jobs;\n",
    );
    write_crate_file(dir.path(), "crates/app", "run_jobs.rs", "pub struct Job;\n");
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games.rs",
        "use crate::run_jobs::Job;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/app",
        "save_game.rs",
        "use crate::run_jobs::Job;\n",
    );
    let findings = check(dir.path());
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn a_composer_may_import_flows_but_a_flow_cannot_import_a_composer() {
    let dir = workspace_with(
        "[[composer]]\nmodule = \"ui::show_settings\"\nreason = \"The settings page gathers flow settings.\"\n",
    );
    write_crate_file(
        dir.path(),
        "crates/ui",
        "lib.rs",
        "mod find_games;\nmod save_game;\nmod show_settings;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/ui",
        "find_games.rs",
        "pub struct Thing;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/ui",
        "show_settings.rs",
        "use crate::find_games::Thing;\npub struct Page;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/ui",
        "save_game.rs",
        "use crate::show_settings::Page;\n",
    );
    let findings = check(dir.path());
    let finding = single(&findings, "flow-import");
    assert_eq!(finding.file, Path::new("crates/ui/src/save_game.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("composer"));
}

#[test]
fn a_shared_module_cannot_import_a_composer() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n\n[[composer]]\nmodule = \"ui::show_settings\"\nreason = \"The settings page gathers flow settings.\"\n",
    );
    let root = dir.path();
    write_crate_file(root, "crates/ui", "lib.rs", "mod show_settings;\n");
    write_crate_file(root, "crates/ui", "show_settings.rs", "pub struct Page;\n");
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod run_jobs;\nmod save_game;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "run_jobs.rs",
        "use kingfisher_ui::show_settings::Page;\npub struct Job;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use crate::run_jobs::Job;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use crate::run_jobs::Job;\n",
    );
    let findings = check(root);
    let finding = single(&findings, "flow-import");
    assert_eq!(finding.file, Path::new("crates/app/src/run_jobs.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("composer"));
}

#[test]
fn main_rs_is_not_a_crate_root() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(root, "crates/app", "find_games.rs", "");
    write_crate_file(root, "crates/app", "main.rs", "fn main() {}\n");
    let findings = check(root);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn a_local_self_glob_is_not_forbidden() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "mod find_inner {}\nuse self::find_inner::*;\n",
    );
    let findings = check(root);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn composers_may_import_another_composer() {
    let dir = workspace_with(
        "[[composer]]\nmodule = \"ui::show_settings\"\nreason = \"The settings page gathers flow settings.\"\n\n[[composer]]\nmodule = \"ui::find_settings\"\nreason = \"The search page gathers flow settings.\"\n",
    );
    let root = dir.path();
    write_crate_file(
        root,
        "crates/ui",
        "lib.rs",
        "mod find_settings;\nmod show_settings;\n",
    );
    write_crate_file(root, "crates/ui", "find_settings.rs", "pub struct Page;\n");
    write_crate_file(
        root,
        "crates/ui",
        "show_settings.rs",
        "use crate::find_settings::Page;\n",
    );
    let findings = check(root);
    assert!(findings.is_empty(), "{findings:#?}");
}
