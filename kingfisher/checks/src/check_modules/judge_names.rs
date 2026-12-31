//! Checks module names against the verbs and forbidden words.

use crate::report_finding::{Finding, Severity};

use super::read_modules::{ModuleInfo, Workspace};
use super::read_register::Config;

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

fn name_problem(module: &ModuleInfo, name: &str, config: &Config) -> Option<String> {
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
