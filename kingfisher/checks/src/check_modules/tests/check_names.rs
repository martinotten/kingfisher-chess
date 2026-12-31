//! Tests for module naming.

use std::path::Path;

use super::create_workspace::{
    check, single, with_rule, workspace, workspace_with, write_crate_file,
};

#[test]
fn a_flow_named_after_a_verb_passes() {
    let dir = workspace();
    write_crate_file(
        dir.path(),
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(dir.path(), "crates/app", "find_games.rs", "");
    write_crate_file(dir.path(), "crates/app", "save_game.rs", "");
    let findings = check(dir.path());
    assert!(
        with_rule(&findings, "module-name").is_empty(),
        "{findings:#?}"
    );
}

#[test]
fn a_top_level_module_must_start_with_a_verb() {
    let dir = workspace();
    write_crate_file(
        dir.path(),
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod thing;\n",
    );
    write_crate_file(dir.path(), "crates/app", "find_games.rs", "");
    write_crate_file(dir.path(), "crates/app", "thing.rs", "");
    let findings = check(dir.path());
    let finding = single(&findings, "module-name");
    assert_eq!(finding.file, Path::new("crates/app/src/lib.rs"));
    assert_eq!(finding.line, Some(2));
    assert!(finding.message.contains("thing") && finding.message.contains("verb"));
}

#[test]
fn a_forbidden_word_is_rejected_anywhere_in_the_name() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod find_utils;\n");
    write_crate_file(dir.path(), "crates/app", "find_utils.rs", "");
    let findings = check(dir.path());
    let finding = single(&findings, "module-name");
    assert_eq!(finding.file, Path::new("crates/app/src/lib.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("utils"));
}

#[test]
fn naming_rules_apply_at_every_depth() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games.rs",
        "mod types;\nmod save_game;\n",
    );
    write_crate_file(dir.path(), "crates/app", "find_games/types.rs", "");
    write_crate_file(dir.path(), "crates/app", "find_games/save_game.rs", "");
    let findings = check(dir.path());
    let finding = single(&findings, "module-name");
    assert_eq!(finding.file, Path::new("crates/app/src/find_games.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("types"));
}

#[test]
fn a_vague_verb_is_rejected_even_when_the_config_lists_it() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod manage_games;\n");
    write_crate_file(dir.path(), "crates/app", "manage_games.rs", "");
    let findings = check(dir.path());
    let finding = single(&findings, "module-name");
    assert_eq!(finding.file, Path::new("crates/app/src/lib.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("says nothing"));
}

#[test]
fn role_names_are_allowed_inside_a_module() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games.rs",
        "mod port {}\nmod error {}\nmod tests {}\n",
    );
    let findings = check(dir.path());
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn a_role_name_is_rejected_at_top_level() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod port;\n");
    write_crate_file(dir.path(), "crates/app", "port.rs", "");
    let findings = check(dir.path());
    let finding = single(&findings, "module-name");
    assert_eq!(finding.file, Path::new("crates/app/src/lib.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("role name `port`"));
}

#[test]
fn only_a_registered_domain_shared_module_may_have_a_concept_name() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"domain::game_tree\"\nrule = \"x\"\nusers = [\"app::find_games\", \"app::save_game\"]\n\n[[shared]]\nmodule = \"app::game_tree\"\nrule = \"y\"\nusers = [\"app::find_games\", \"app::save_game\"]\n",
    );
    write_crate_file(dir.path(), "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(dir.path(), "crates/domain", "game_tree.rs", "");
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod game_tree;\n");
    write_crate_file(dir.path(), "crates/app", "game_tree.rs", "");
    let findings = check(dir.path());
    let finding = single(&findings, "module-name");
    assert_eq!(finding.file, Path::new("crates/app/src/lib.rs"));
    assert_eq!(finding.line, Some(1));
}

#[test]
fn desktop_and_checks_modules_follow_the_naming_rules_but_not_main_and_lib() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/desktop", "main.rs", "mod utils {}\n");
    write_crate_file(dir.path(), "checks", "lib.rs", "mod manage_games;\n");
    write_crate_file(dir.path(), "checks", "manage_games.rs", "");
    let findings = check(dir.path());
    let names = with_rule(&findings, "module-name");
    assert_eq!(names.len(), 2, "{findings:#?}");
    assert!(
        names
            .iter()
            .any(|f| f.file == Path::new("crates/desktop/src/main.rs"))
    );
    assert!(
        names
            .iter()
            .any(|f| f.file == Path::new("checks/src/lib.rs"))
    );
}
