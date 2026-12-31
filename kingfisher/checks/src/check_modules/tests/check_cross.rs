//! Tests for imports inside inline code and macro tokens.

use std::collections::BTreeSet;
use std::path::Path;

use super::create_workspace::{
    check, single, with_rule, workspace, workspace_with, write_crate_file,
};

#[test]
fn inline_paths_in_expressions_types_patterns_bounds_and_impls_are_checked() {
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
        "pub struct Local;\npub trait Tr {}\npub struct Ty;\npub enum Choice { A }\npub fn make() -> Ty { Ty }\n",
    );
    let code = [
        "pub struct Local;",
        "impl crate::find_games::Tr for Local {}",
        "pub fn run<T: crate::find_games::Tr>(value: crate::find_games::Ty) -> crate::find_games::Ty {",
        "    let _ = crate::find_games::make();",
        "    match crate::find_games::Choice::A {",
        "        crate::find_games::Choice::A => value,",
        "        _ => value,",
        "    }",
        "}",
    ]
    .join("\n");
    write_crate_file(dir.path(), "crates/app", "save_game.rs", &code);
    let findings = check(dir.path());
    let lines: BTreeSet<usize> = with_rule(&findings, "flow-import")
        .iter()
        .filter_map(|finding| finding.line)
        .collect();
    assert_eq!(lines, BTreeSet::from([2, 3, 4, 5, 6]));
}

#[test]
fn macro_tokens_are_scanned_for_paths() {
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
        "pub struct Ty;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/domain",
        "lib.rs",
        "mod analyse_position;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/domain",
        "analyse_position.rs",
        "pub struct Thing;\n",
    );
    let code = [
        "pub fn a() { let _ = vec![crate::find_games::Ty]; }",
        "pub fn b() { let _ = format!(\"{}\", crate::find_games::Ty); }",
        "pub fn c() { let _ = vec![super::find_games::Ty]; }",
        "pub fn d() { let _ = vec![kingfisher_domain::analyse_position::Thing]; }",
        "pub fn e() { let _ = probe!(crate::<T>); }",
        "pub fn f() { let _ = probe!(a: b); }",
        "pub fn g() { let _ = vec![::kingfisher_domain::analyse_position::Thing]; }",
        "pub fn h() { let _ = probe!(::<T>); }",
        "pub fn i() { let _ = vec![(crate::find_games::Ty)]; }",
        "pub fn j() { let _ = probe!(foo::crate::find_games::Ty); }",
        "pub fn k() { let _ = probe!(\"crate::find_games::Ty\"); }",
    ]
    .join("\n");
    write_crate_file(dir.path(), "crates/app", "save_game.rs", &code);
    let findings = check(dir.path());
    let lines: BTreeSet<usize> = with_rule(&findings, "flow-import")
        .iter()
        .filter_map(|finding| finding.line)
        .collect();
    assert_eq!(lines, BTreeSet::from([1, 2, 3, 4, 7, 9, 10]));
}

#[test]
fn test_code_obeys_import_rules() {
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
        "pub struct Thing;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/app",
        "save_game.rs",
        "#[cfg(test)]\nmod tests {\n    use crate::find_games::Thing;\n}\n",
    );
    let findings = check(dir.path());
    let finding = single(&findings, "flow-import");
    assert_eq!(finding.file, Path::new("crates/app/src/save_game.rs"));
    assert_eq!(finding.line, Some(3));
}

#[test]
fn desktop_and_checks_are_exempt_from_import_rules() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod save_game;\n");
    write_crate_file(
        dir.path(),
        "crates/app",
        "save_game.rs",
        "pub struct Thing;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/desktop",
        "main.rs",
        "mod find_thing;\nfn main() {}\n",
    );
    write_crate_file(
        dir.path(),
        "crates/desktop",
        "find_thing.rs",
        "use kingfisher_app::save_game::Thing;\nuse crate::find_thing::*;\n",
    );
    write_crate_file(
        dir.path(),
        "checks",
        "lib.rs",
        "pub mod find_thing;\npub mod save_thing;\n",
    );
    write_crate_file(
        dir.path(),
        "checks",
        "find_thing.rs",
        "use crate::find_thing::*;\nuse crate::save_thing::Thing;\n",
    );
    write_crate_file(dir.path(), "checks", "save_thing.rs", "pub struct Thing;\n");
    let findings = check(dir.path());
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn a_reference_to_a_crate_root_is_reported() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain;\nuse kingfisher_app;\n",
    );
    write_crate_file(root, "crates/domain", "lib.rs", "");
    let findings = check(root);
    let imports = with_rule(&findings, "flow-import");
    assert_eq!(imports.len(), 2, "{findings:#?}");
    assert!(
        imports
            .iter()
            .all(|finding| finding.file == Path::new("crates/app/src/find_games.rs"))
    );
    assert!(imports.iter().any(
        |finding| finding.line == Some(1) && finding.message.contains("crate root of `domain`")
    ));
    assert!(
        imports
            .iter()
            .any(|finding| finding.line == Some(2)
                && finding.message.contains("crate root of `app`"))
    );
}

#[test]
fn a_self_leaf_in_a_nested_use_group_is_followed() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(root, "crates/app", "find_games.rs", "pub struct Thing;\n");
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use crate::find_games::{self, Thing};\n",
    );
    let findings = check(root);
    let imports = with_rule(&findings, "flow-import");
    assert!(!imports.is_empty());
    assert!(imports.iter().all(|f| f.line == Some(1)));
}

#[test]
fn every_layer_library_name_is_recognized() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    let uses = [
        "use kingfisher_ui::save_game::Ui;",
        "use kingfisher_engine::save_game::Engine;",
        "use kingfisher_duckdb::save_game::Duck;",
        "use kingfisher_files::save_game::Files;",
        "use kingfisher_network::save_game::Network;",
        "use kingfisher_sound::save_game::Sound;",
        "use kingfisher_desktop::save_game::Desktop;",
        "use kingfisher_checks::save_game::Checks;",
        "use kingfisher_app::save_game::App;",
        "use kingfisher_domain::save_game::Domain;",
    ]
    .join("\n");
    write_crate_file(root, "crates/app", "find_games.rs", &uses);
    let findings = check(root);
    let lines: BTreeSet<usize> = with_rule(&findings, "flow-import")
        .iter()
        .filter_map(|finding| finding.line)
        .collect();
    assert_eq!(lines, (1..=10).collect::<BTreeSet<_>>());
}

#[test]
fn only_cfg_test_marks_code_as_tests() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "#[inline]\nfn helper() {\n    use super::*;\n}\n#[cfg(unix)]\nfn platform() {\n    use super::*;\n}\n",
    );
    let findings = check(root);
    let globs = with_rule(&findings, "glob-import");
    assert_eq!(globs.len(), 2, "{findings:#?}");
    let lines: BTreeSet<usize> = globs.iter().filter_map(|finding| finding.line).collect();
    assert_eq!(lines, BTreeSet::from([3, 7]));
}

#[test]
fn inline_module_paths_are_resolved_relative_to_their_parent() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "mod find_inner {\n    use super::find_inner::Thing;\n    pub struct Thing;\n}\n",
    );
    let findings = check(root);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn a_shared_module_importing_a_same_named_flow_in_another_crate_is_rejected() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n",
    );
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod run_jobs;\n");
    write_crate_file(root, "crates/domain", "run_jobs.rs", "pub struct Thing;\n");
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
        "use kingfisher_domain::run_jobs::Thing;\npub struct Job;\n",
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
    assert!(finding.message.contains("same-named flow"));
}
