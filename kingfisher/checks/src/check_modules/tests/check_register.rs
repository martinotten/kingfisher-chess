//! Tests for the shared and composer register.

use std::path::Path;

use super::create_workspace::{
    check, line_of, single, with_rule, workspace_with, write_crate_file,
};

#[test]
fn registered_users_must_match_the_code_and_name_missing_and_surplus() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\", \"app::analyse_position\"]\n",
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
        "analyse_position.rs",
        "pub struct Other;\n",
    );
    write_crate_file(root, "crates/app", "run_jobs.rs", "pub struct Job;\n");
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
    let finding = single(&findings, "shared-users");
    assert_eq!(finding.file, Path::new("quality/modules.toml"));
    assert_eq!(
        finding.line,
        Some(line_of(root, "module = \"app::run_jobs\""))
    );
    assert!(finding.message.contains("missing users: app::save_game"));
    assert!(
        finding
            .message
            .contains("surplus users: app::analyse_position")
    );
}

#[test]
fn a_shared_module_needs_at_least_two_users_even_if_the_list_matches() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\"]\n",
    );
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod run_jobs;\n",
    );
    write_crate_file(root, "crates/app", "run_jobs.rs", "pub struct Job;\n");
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use crate::run_jobs::Job;\n",
    );
    let findings = check(root);
    let finding = single(&findings, "shared-users");
    assert_eq!(finding.file, Path::new("quality/modules.toml"));
    assert_eq!(
        finding.line,
        Some(line_of(root, "module = \"app::run_jobs\""))
    );
    assert!(
        finding
            .message
            .contains("needs at least two users, found 1")
    );
}

#[test]
fn references_from_test_code_do_not_count_as_shared_users() {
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
    write_crate_file(root, "crates/app", "run_jobs.rs", "pub struct Job;\n");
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
        "#[cfg(test)]\nmod tests {\n    use crate::run_jobs::Job;\n}\n",
    );
    let findings = check(root);
    let finding = single(&findings, "shared-users");
    assert!(finding.message.contains("surplus users: app::save_game"));
    assert!(finding.message.contains("at least two users, found 1"));
}

#[test]
fn users_can_be_flows_composers_and_other_shared_modules_across_crates() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\", \"ui::show_settings\", \"domain::game_tree\"]\n\n[[shared]]\nmodule = \"domain::game_tree\"\nrule = \"Game state follows one tree rule.\"\nusers = [\"app::find_games\", \"app::save_game\"]\n\n[[composer]]\nmodule = \"ui::show_settings\"\nreason = \"The settings page gathers flow settings.\"\n",
    );
    let root = dir.path();
    write_crate_file(root, "crates/domain", "lib.rs", "mod game_tree;\n");
    write_crate_file(
        root,
        "crates/domain",
        "game_tree.rs",
        "use kingfisher_app::run_jobs::Job;\npub struct Input;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod run_jobs;\nmod save_game;\n",
    );
    write_crate_file(root, "crates/app", "run_jobs.rs", "pub struct Job;\n");
    write_crate_file(
        root,
        "crates/app",
        "find_games.rs",
        "use crate::run_jobs::Job;\nuse kingfisher_domain::game_tree::Input;\n",
    );
    write_crate_file(
        root,
        "crates/app",
        "save_game.rs",
        "use kingfisher_domain::game_tree::Input;\n",
    );
    write_crate_file(root, "crates/ui", "lib.rs", "mod show_settings;\n");
    write_crate_file(
        root,
        "crates/ui",
        "show_settings.rs",
        "use kingfisher_app::run_jobs::Job;\n",
    );
    let findings = check(root);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn unknown_empty_and_duplicate_registrations_are_reported() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::missing_flow\"\nrule = \"x\"\nusers = []\n\n[[shared]]\nmodule = \"app::find_games\"\nrule = \"\"\nusers = []\n\n[[shared]]\nmodule = \"app::find_games\"\nrule = \"y\"\nusers = []\n\n[[composer]]\nmodule = \"app::missing_composer\"\nreason = \"x\"\n\n[[composer]]\nmodule = \"app::find_games\"\nreason = \"\"\n\n[[composer]]\nmodule = \"app::find_games\"\nreason = \"y\"\n",
    );
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(root, "crates/app", "find_games.rs", "");
    let findings = check(root);
    let shared = with_rule(&findings, "shared-unknown");
    assert_eq!(shared.len(), 3, "{findings:#?}");
    let composer = with_rule(&findings, "composer-unknown");
    assert_eq!(composer.len(), 3, "{findings:#?}");
    let shared_text = shared
        .iter()
        .map(|finding| finding.message.as_str())
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(shared_text.contains("does not exist"), "{shared_text}");
    assert!(shared_text.contains("empty rule"), "{shared_text}");
    assert!(shared_text.contains("more than once"), "{shared_text}");
    let composer_text = composer
        .iter()
        .map(|finding| finding.message.as_str())
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(composer_text.contains("does not exist"), "{composer_text}");
    assert!(composer_text.contains("empty reason"), "{composer_text}");
    assert!(composer_text.contains("more than once"), "{composer_text}");
    assert!(shared.iter().chain(composer.iter()).all(|finding| {
        finding.file == Path::new("quality/modules.toml") && finding.line.is_some()
    }));
}

#[test]
fn malformed_and_unknown_crate_registrations_are_reported() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"bad\"\nrule = \"x\"\nusers = []\n\n[[shared]]\nmodule = \"app::find_games::extra\"\nrule = \"x\"\nusers = []\n\n[[shared]]\nmodule = \"nope::find_games\"\nrule = \"x\"\nusers = []\n\n[[shared]]\nmodule = \"::find_games\"\nrule = \"x\"\nusers = []\n\n[[shared]]\nmodule = \"app::\"\nrule = \"x\"\nusers = []\n\n[[composer]]\nmodule = \"bad\"\nreason = \"x\"\n\n[[composer]]\nmodule = \"nope::find_games\"\nreason = \"x\"\n",
    );
    let root = dir.path();
    write_crate_file(root, "crates/app", "lib.rs", "mod find_games;\n");
    write_crate_file(root, "crates/app", "find_games.rs", "");
    let findings = check(root);
    let shared = with_rule(&findings, "shared-unknown");
    assert_eq!(shared.len(), 5, "{findings:#?}");
    let composer = with_rule(&findings, "composer-unknown");
    assert_eq!(composer.len(), 2, "{findings:#?}");
    let shared_text = shared
        .iter()
        .map(|finding| finding.message.as_str())
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(shared_text.contains("not `<crate>::<module>`"));
    assert!(shared_text.contains("unknown crate `nope`"));
    let composer_text = composer
        .iter()
        .map(|finding| finding.message.as_str())
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(composer_text.contains("unknown crate `nope`"));
}

#[test]
fn references_from_the_module_itself_and_crate_roots_are_not_users() {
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
    write_crate_file(
        root,
        "crates/app",
        "run_jobs.rs",
        "pub struct Job;\npub fn touch() { let _ = crate::run_jobs::Job; }\n",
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
        "crates/desktop",
        "main.rs",
        "use kingfisher_app::run_jobs::Job;\nfn main() {}\n",
    );
    let findings = check(root);
    assert!(findings.is_empty(), "{findings:#?}");
}

#[test]
fn only_missing_users_are_reported() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\"]\n",
    );
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod find_games;\nmod run_jobs;\nmod save_game;\n",
    );
    write_crate_file(root, "crates/app", "run_jobs.rs", "pub struct Job;\n");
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
    let finding = single(&findings, "shared-users");
    assert!(finding.message.contains("missing users: app::save_game"));
    assert!(!finding.message.contains("surplus users"));
    assert!(!finding.message.contains("needs at least"));
}

#[test]
fn only_surplus_users_are_reported() {
    let dir = workspace_with(
        "[[shared]]\nmodule = \"app::run_jobs\"\nrule = \"A result counts only for the run that asked for it.\"\nusers = [\"app::find_games\", \"app::save_game\", \"app::analyse_position\"]\n",
    );
    let root = dir.path();
    write_crate_file(
        root,
        "crates/app",
        "lib.rs",
        "mod analyse_position;\nmod find_games;\nmod run_jobs;\nmod save_game;\n",
    );
    write_crate_file(root, "crates/app", "run_jobs.rs", "pub struct Job;\n");
    write_crate_file(root, "crates/app", "analyse_position.rs", "");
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
    let finding = single(&findings, "shared-users");
    assert!(
        finding
            .message
            .contains("surplus users: app::analyse_position")
    );
    assert!(!finding.message.contains("missing users"));
    assert!(!finding.message.contains("needs at least"));
}
