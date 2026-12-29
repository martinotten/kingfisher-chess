//! Tests for cycles and for shared modules that split into disconnected parts.

use std::path::Path;

use crate::report_finding::Severity;

use super::create_workspace::{check, single, workspace_with, write_crate_file};

const SPLIT_CONFIG: &str = "[[shared]]\nmodule = \"domain::game_tree\"\nrule = \"Game state follows one tree rule.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n";

#[test]
fn a_cycle_between_top_level_modules_is_reported_with_its_path() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::find_games\"\nrule = \"x\"\nusers = [\"app::save_game\", \"app::analyse_position\"]\n\n[[shared]]\nmodule = \"app::save_game\"\nrule = \"y\"\nusers = [\"app::find_games\", \"app::analyse_position\"]\n",
    );
    let root = dir.path();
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
        "use crate::save_game::Thing;\npub struct Other;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use crate::find_games::Thing;\npub struct Other;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "analyse_position.rs",
        "use crate::find_games::Other;\nuse crate::save_game::Other;\n",
    );
    let findings = check(root);
    let finding = single(&findings, "module-cycle");
    assert_eq!(finding.file, Path::new("crates/app/src/save_game.rs"));
    assert_eq!(finding.line, Some(1));
    let expected = "app::find_games -> app::save_game -> app::find_games";
    assert!(finding.message.contains(expected), "{}", finding.message);
}

#[test]
fn an_acyclic_module_graph_has_no_cycle_finding() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"x\"\nusers = [\"app::find_games\", \"app::analyse_position\"]\n\n[[shared]]\nmodule = \"app::save_game\"\nrule = \"y\"\nusers = [\"app::run_jobs\", \"app::analyse_position\"]\n",
    );
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod analyse_position;\nmod find_games;\nmod run_jobs;\nmod save_game;\n",
    );
    write_crate_file(root, "crates/app", "save_game.rs", "pub struct Job;\n");
    write_crate_file(
        root,
        "crates/app",
        "run_jobs.rs",
        "use crate::save_game::Job;\npub struct Run;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use crate::run_jobs::Run;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "analyse_position.rs",
        "use crate::run_jobs::Run;\nuse crate::save_game::Job;\n",
    );
    let findings = check(root);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn a_shared_module_with_unconnected_item_groups_warns() {
    let dir = workspace_with(SPLIT_CONFIG);
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "pub fn used_by_one() {}\npub fn used_by_two() {}\npub fn unused() {}\n",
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
    assert_eq!(finding.severity, Severity::Warning);
    assert_eq!(finding.file, Path::new("crates/domain/src/lib.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("used_by_one"));
    assert!(finding.message.contains("used_by_two"));
    assert!(finding.message.contains("[app::find_games, used_by_one]"));
    assert!(finding.message.contains("[app::save_game, used_by_two]"));
    assert!(!finding.message.contains("unused"));
}

#[test]
fn a_cohesive_shared_module_has_no_split_warning() {
    let dir = workspace_with(SPLIT_CONFIG);
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "pub fn used_by_one() { used_by_two(); }\npub fn used_by_two() {}\npub fn unused() {}\n",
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
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn item_mentions_connect_users_and_inactive_items_are_ignored() {
    let dir = workspace_with(SPLIT_CONFIG);
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "pub fn first() { let _ = format!(\"{}\", second()); }\npub fn second() { third(); }\npub fn third() {}\npub fn unused_one() { unused_two(); }\npub fn unused_two() { unused_one(); }\n",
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
        "use kingfisher_domain::game_tree::first;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use kingfisher_domain::game_tree::third;\n",
    );
    let findings = check(root);
    assert!(findings.is_empty(), "{findings:#?}");
}
