//! Tests for the item graph used by the split-module warning.

use super::create_workspace::{check, single, with_rule, workspace_with, write_crate_file};

const SPLIT_CONFIG: &str = "[[shared]]\nmodule = \"domain::game_tree\"\nrule = \"Game state follows one tree rule.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n";

#[test]
fn every_public_item_kind_is_named_in_the_split_warning() {
    let dir = workspace_with(SPLIT_CONFIG);
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "pub const LIMIT: usize = 1;\npub enum Choice { One }\npub mod find_nested {}\npub static COUNT: usize = 0;\npub struct Job;\npub trait Runner {}\npub trait RunnerAlias = Runner;\npub type Jobs = Vec<Job>;\npub union Raw { pub value: u8 }\npub fn used_by_two() {}\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain::game_tree::{LIMIT, Choice, find_nested, COUNT, Job, Runner, RunnerAlias, Jobs, Raw};\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use kingfisher_domain::game_tree::used_by_two;\n",
    );
    let findings = check(root);
    let finding = single(&findings, "split-module");
    for name in [
        "LIMIT",
        "Choice",
        "find_nested",
        "COUNT",
        "Job",
        "Runner",
        "RunnerAlias",
        "Jobs",
        "Raw",
        "used_by_two",
    ] {
        assert!(
            finding.message.contains(name),
            "missing {name}: {}",
            finding.message
        );
    }
}

#[test]
fn private_items_are_not_part_of_the_split_graph() {
    let dir = workspace_with(SPLIT_CONFIG);
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "fn hidden() {}\npub fn visible() {}\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain::game_tree::hidden;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use kingfisher_domain::game_tree::visible;\n",
    );
    let findings = check(root);
    assert!(
        with_rule(&findings, "split-module").is_empty(),
        "{findings:#?}"
    );
}

#[test]
fn impl_blocks_connect_items_to_the_type_they_implement() {
    let dir = workspace_with(SPLIT_CONFIG);
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "pub struct Job;\nimpl Job { fn helper(&self) { used_by_one(); } }\npub fn used_by_one() {}\npub fn used_by_two() {}\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain::game_tree::Job;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use kingfisher_domain::game_tree::used_by_one;\n",
    );
    let findings = check(root);
    assert!(
        with_rule(&findings, "split-module").is_empty(),
        "{findings:#?}"
    );
}

#[test]
fn a_self_reference_from_the_shared_module_is_not_a_user() {
    let dir = workspace_with(SPLIT_CONFIG);
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "pub fn used_by_one() {}\npub fn used_by_two() {}\npub fn self_only() { self_only(); }\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain::game_tree::used_by_one;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use kingfisher_domain::game_tree::used_by_one;\n",
    );
    let findings = check(root);
    assert!(
        with_rule(&findings, "split-module").is_empty(),
        "{findings:#?}"
    );
}

#[test]
fn test_code_does_not_add_split_users() {
    let dir = workspace_with(SPLIT_CONFIG);
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "pub fn used_by_one() {}\npub fn used_by_two() {}\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod analyse_position;\nmod find_games;\nmod save_game;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain::game_tree::used_by_one;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use kingfisher_domain::game_tree::used_by_one;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "analyse_position.rs",
        "#[cfg(test)]\nmod tests {\n    use kingfisher_domain::game_tree::used_by_two;\n}\n",
    );
    let findings = check(root);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn split_users_can_be_in_other_crates() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"domain::game_tree\"\nrule = \"Game state follows one tree rule.\"\nusers = [\"app::find_games\", \"ui::show_settings\"]\n",
    );
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "pub fn used_by_one() {}\npub fn used_by_two() {}\n",
    );
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain::game_tree::used_by_one;\n",
    );
    write_crate_file(root, "crates/ui", "lib.rs", "mod show_settings;\n");
    write_crate_file(
        root,
        "crates/ui",
        "show_settings.rs",
        "use kingfisher_domain::game_tree::used_by_two;\n",
    );
    let findings = check(root);
    assert_eq!(
        with_rule(&findings, "split-module").len(),
        1,
        "{findings:#?}"
    );
}

#[test]
fn references_to_another_crate_with_the_same_module_name_are_not_split_users() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n",
    );
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod run_jobs;\n");
    write_crate_file(root, "crates/domain", "run_jobs.rs", "pub struct Other;\n");
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod analyse_position;\nmod find_games;\nmod run_jobs;\nmod save_game;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "run_jobs.rs",
        "pub struct Job;\npub struct Other;\n",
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
    write_crate_file(
        root,
        "crates/app",
        "analyse_position.rs",
        "use kingfisher_domain::run_jobs::Other;\n",
    );
    let findings = check(root);
    assert!(
        with_rule(&findings, "split-module").is_empty(),
        "{findings:#?}"
    );
}

#[test]
fn references_to_another_module_are_not_split_users() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n",
    );
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod analyse_position;\nmod find_games;\nmod run_jobs;\nmod save_game;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "run_jobs.rs",
        "pub struct Job;\npub struct Other;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use crate::run_jobs::Job;\npub struct Other;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use crate::run_jobs::Job;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "analyse_position.rs",
        "use crate::find_games::Other;\n",
    );
    let findings = check(root);
    assert!(
        with_rule(&findings, "split-module").is_empty(),
        "{findings:#?}"
    );
}

#[test]
fn shared_module_lookup_ignores_nested_modules_with_the_same_name() {
    let dir = workspace_with(SPLIT_CONFIG);
    let root = dir.path();
    write_crate_file(
        root,
        "crates/domain",
        "lib.rs",
        "mod analyse_position;\nmod game_tree;\n",
    );
    write_crate_file(
        root,
        "crates/domain",
        "analyse_position.rs",
        "mod game_tree {}\n",
    );
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "pub fn used_by_one() {}\npub fn used_by_two() {}\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain::game_tree::used_by_one;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use kingfisher_domain::game_tree::used_by_two;\n",
    );
    let findings = check(root);
    let finding = single(&findings, "split-module");
    assert_eq!(
        finding.file,
        std::path::Path::new("crates/domain/src/lib.rs")
    );
    assert_eq!(finding.line, Some(2));
}
