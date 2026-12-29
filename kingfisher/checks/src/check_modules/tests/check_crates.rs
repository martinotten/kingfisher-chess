//! Tests for imports between crates.

use std::path::Path;

use super::create_workspace::{
    check, single, with_rule, workspace, workspace_with, write_crate_file,
};

#[test]
fn another_crate_allows_only_the_same_named_flow() {
    let dir = workspace();
    write_crate_file(dir.path(), "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain::save_game::Thing;\n",
    );
    write_crate_file(dir.path(), "crates/domain", "lib.rs", "mod save_game;\n");
    write_crate_file(
        dir.path(),
        "crates/domain",
        "save_game.rs",
        "pub struct Thing;\n",
    );
    let findings = check(dir.path());
    let finding = single(&findings, "flow-import");
    assert_eq!(finding.file, Path::new("crates/app/src/find_games.rs"));
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("same-named flow"));

    let allowed = workspace();
    write_crate_file(allowed.path(), "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(
        allowed.path(),
        "crates/app",
        "find_games.rs",
        "use kingfisher_domain::find_games::Thing;\n",
    );
    write_crate_file(
        allowed.path(),
        "crates/domain",
        "lib.rs",
        "mod find_games;\n",
    );
    write_crate_file(
        allowed.path(),
        "crates/domain",
        "find_games.rs",
        "pub struct Thing;\n",
    );
    assert!(check(allowed.path()).is_empty());
}

#[test]
fn a_cross_crate_import_of_a_shared_module_is_allowed() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"domain::game_tree\"\nrule = \"Game state follows one tree rule.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n",
    );
    write_crate_file(dir.path(), "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        dir.path(),
        "crates/domain",
        "game_tree.rs",
        "pub fn used_by_one() {}\n",
    );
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
        "use kingfisher_domain::game_tree::used_by_one;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/app",
        "save_game.rs",
        "use kingfisher_domain::game_tree::used_by_one;\n",
    );
    let findings = check(dir.path());
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn nested_use_groups_renames_and_self_paths_are_followed() {
    let dir = workspace();
    write_crate_file(
        dir.path(),
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod save_game;\nmod analyse_position;\n",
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
        "analyse_position.rs",
        "pub struct Thing;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/app",
        "save_game.rs",
        "use crate::{find_games::Thing, analyse_position::{self as a, Thing as T}};\n",
    );
    let findings = check(dir.path());
    let imports = with_rule(&findings, "flow-import");
    assert!(imports.len() >= 2, "{findings:#?}");
    assert!(imports.iter().all(|f| f.line == Some(1)));
    assert!(
        imports
            .iter()
            .all(|f| f.file == Path::new("crates/app/src/save_game.rs"))
    );
}

#[test]
fn an_alias_is_caught_at_the_use() {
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
        "use crate::find_games as f;\npub fn run() -> f::Thing { f::make() }\n",
    );
    let findings = check(dir.path());
    let finding = single(&findings, "flow-import");
    assert_eq!(finding.file, Path::new("crates/app/src/save_game.rs"));
    assert_eq!(finding.line, Some(1));
}

#[test]
fn super_paths_are_resolved_relative_to_the_module() {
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
        "mod find_inner;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/app",
        "find_games/find_inner.rs",
        "use super::super::save_game::Thing;\n",
    );
    write_crate_file(
        dir.path(),
        "crates/app",
        "save_game.rs",
        "pub struct Thing;\n",
    );
    let findings = check(dir.path());
    let finding = single(&findings, "flow-import");
    assert_eq!(
        finding.file,
        Path::new("crates/app/src/find_games/find_inner.rs")
    );
    assert_eq!(finding.line, Some(1));
    assert!(finding.message.contains("save_game"));
}
