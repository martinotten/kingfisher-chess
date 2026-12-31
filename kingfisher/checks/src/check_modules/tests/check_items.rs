//! Tests for inline modules, item kinds and module files.

use std::path::Path;

use super::create_workspace::{
    check, single, with_rule, workspace, workspace_with, write_crate_file,
};

const INLINE_SHARED: &str = "[[shared]]\nmodule = \"domain::game_tree\"\nrule = \"Game state follows one tree rule.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n";

const MANY_ITEMS: &str = r#"extern crate core;
macro_rules! helper { () => {}; }
extern "C" {}
pub const LIMIT: usize = 1;
pub enum Choice { One }
pub static COUNT: usize = 0;
pub struct Job;
pub trait Runner {}
pub trait RunnerAlias = Runner;
pub type Jobs = Vec<Job>;
pub union Raw { pub value: u8 }
pub mod find_nested {}
pub fn used_by_one() {
    let _ = format!("{}", (used_by_two()));
    let _ = crate::run_jobs::used_by_two();
    let _ = self::used_by_two();
    let _ = used_by_one_count();
}
pub fn used_by_two() {}
pub fn recurse() { recurse(); }
fn used_by_one_count() -> usize { 1 }
struct Private;
impl Private {}
impl (Private) {}
impl Job { fn extra() { used_by_two(); } }
"#;

#[test]
fn an_inline_shared_module_is_checked_as_well() {
    let dir = workspace_with(INLINE_SHARED);
    let root = dir.path();
    write_crate_file(
        root,
        "crates/domain",
        "lib.rs",
        "mod game_tree {\n    pub fn used_by_one() {}\n    pub fn used_by_two() {}\n}\n",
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
    assert_eq!(finding.file, Path::new("crates/domain/src/lib.rs"));
    assert_eq!(finding.line, Some(1));
}

#[test]
fn every_public_item_kind_is_collected_and_scanned_for_mentions() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n",
    );
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod run_jobs;\nmod save_game;\n",
    );
    write_crate_file(root, "crates/app", "run_jobs.rs", MANY_ITEMS);
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use crate::run_jobs::used_by_one;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use crate::run_jobs::used_by_two;\n",
    );
    let findings = check(root);
    assert!(
        with_rule(&findings, "split-module").is_empty(),
        "{findings:#?}"
    );
}

#[test]
fn a_shared_module_with_no_public_items_has_no_split_warning() {
    let dir = workspace_with(INLINE_SHARED);
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "fn private_helper() {}\n",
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
        "use kingfisher_domain::game_tree::private_helper;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use kingfisher_domain::game_tree::private_helper;\n",
    );
    let findings = check(root);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn mod_rs_and_orphan_files_are_still_checked() {
    let dir = workspace();
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(root, "crates/app", "find_games/mod.rs", "");
    write_crate_file(root, "crates/app", "save_orphan.rs", "mod thing {}\n");
    let findings = check(root);
    let finding = single(&findings, "module-name");
    assert_eq!(finding.file, Path::new("crates/app/src/save_orphan.rs"));
    assert_eq!(finding.line, Some(1));
}
