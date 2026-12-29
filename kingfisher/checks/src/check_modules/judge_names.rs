//! Checks module names against the verbs and forbidden words.

use crate::report_finding::{Finding, Severity};

use super::define_model::{Config, Workspace};

const VAGUE_VERBS: [&str; 5] = ["manage", "handle", "process", "do", "perform"];

/// Reports every module whose name does not follow the naming rules.
pub(crate) fn judge_names(workspace: &Workspace, config: &Config) -> Vec<Finding> {
    let mut findings = Vec::new();
    for module in &workspace.modules {
        let name = module.name();
        if let Some(message) = name_problem(module, name, config) {
            findings.push(Finding {
                severity: Severity::Error,
                rule: "module-name",
                file: module.file.clone(),
                line: Some(module.line),
                message,
            });
        }
    }
    findings
}

fn name_problem(
    module: &super::define_model::ModuleInfo,
    name: &str,
    config: &Config,
) -> Option<String> {
    let top_level = module.path.len() == 1;
    let first = name.split('_').next().unwrap_or(name);
    if VAGUE_VERBS.contains(&first) {
        return Some(format!(
            "`{name}` starts with `{first}`, which says nothing; name what the module does, \
             such as `find_games` or `save_game`"
        ));
    }
    if let Some(word) = name
        .split('_')
        .find(|word| config.forbidden.contains(*word))
    {
        return Some(format!(
            "`{name}` contains the forbidden name `{word}`; group code by the flow that uses it"
        ));
    }
    if config.roles.contains(name) {
        if top_level {
            return Some(format!(
                "role name `{name}` is only allowed inside a top-level module; \
                 give the top-level module a verb name"
            ));
        }
        return None;
    }
    let concept_allowed =
        top_level && module.crate_short == "domain" && config.is_shared("domain", name);
    if concept_allowed || config.verbs.contains(first) {
        return None;
    }
    Some(format!(
        "`{name}` must start with a verb from quality/modules.toml, such as `find_games`"
    ))
}

#[cfg(test)]
mod test_private {
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    use super::super::define_model::{Config, ModuleInfo, SharedEntry};

    use super::*;

    fn config() -> Config {
        Config {
            verbs: BTreeSet::from(["find".to_owned(), "manage".to_owned()]),
            forbidden: BTreeSet::from(["utils".to_owned()]),
            roles: BTreeSet::from(["port".to_owned()]),
            shared: vec![
                SharedEntry {
                    module: "domain::game_tree".to_owned(),
                    rule: "x".to_owned(),
                    users: Vec::new(),
                    line: None,
                },
                SharedEntry {
                    module: "app::game_tree".to_owned(),
                    rule: "x".to_owned(),
                    users: Vec::new(),
                    line: None,
                },
            ],
            composer: Vec::new(),
        }
    }

    fn module(crate_short: &'static str, path: &[&str]) -> ModuleInfo {
        ModuleInfo {
            crate_short,
            path: path.iter().map(|part| (*part).to_owned()).collect(),
            file: PathBuf::from("x.rs"),
            line: 1,
        }
    }

    #[test]
    fn name_problem_covers_forbidden_vague_role_and_concept_names() {
        let config = config();
        let domain_top = module("domain", &["game_tree"]);
        assert!(name_problem(&domain_top, "game_tree", &config).is_none());
        let app_top = module("app", &["game_tree"]);
        assert!(
            name_problem(&app_top, "game_tree", &config)
                .unwrap()
                .contains("verb")
        );
        let nested = module("domain", &["find_games", "game_tree"]);
        assert!(name_problem(&nested, "game_tree", &config).is_some());
        let mut unregistered = config.clone();
        unregistered.shared.clear();
        assert!(name_problem(&domain_top, "game_tree", &unregistered).is_some());
        let role_top = module("app", &["port"]);
        assert!(
            name_problem(&role_top, "port", &config)
                .unwrap()
                .contains("role name")
        );
        let role_nested = module("app", &["find_games", "port"]);
        assert!(name_problem(&role_nested, "port", &config).is_none());
        let vague = module("app", &["manage_games"]);
        assert!(
            name_problem(&vague, "manage_games", &config)
                .unwrap()
                .contains("says nothing")
        );
        let forbidden = module("app", &["find_utils"]);
        assert!(
            name_problem(&forbidden, "find_utils", &config)
                .unwrap()
                .contains("utils")
        );
        let valid = module("app", &["find_games"]);
        assert!(name_problem(&valid, "find_games", &config).is_none());
    }
}
