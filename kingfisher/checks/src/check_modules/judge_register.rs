//! Checks the shared and composer entries against the workspace.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::report_finding::{Finding, Severity};

use super::read_modules::{Workspace, find_crate};
use super::read_register::{ComposerEntry, Config, SharedEntry};

/// Checks registrations, their users and their wording.
pub(crate) fn judge_register(workspace: &Workspace, config: &Config) -> Vec<Finding> {
    let mut findings = Vec::new();
    judge_shared(workspace, config, &mut findings);
    judge_composer(workspace, config, &mut findings);
    findings
}

fn judge_shared(workspace: &Workspace, config: &Config, findings: &mut Vec<Finding>) {
    let mut seen = BTreeSet::new();
    for entry in &config.shared {
        if !seen.insert(entry.module.as_str()) {
            findings.push(register_finding(
                "shared-unknown",
                entry.line,
                format!(
                    "shared module `{}` is registered more than once",
                    entry.module
                ),
            ));
            continue;
        }
        let target = match validate_shared(workspace, entry) {
            Ok(value) => value,
            Err(message) => {
                findings.push(register_finding("shared-unknown", entry.line, message));
                continue;
            }
        };
        check_shared_users(workspace, entry, target, findings);
    }
}

#[derive(Clone, Copy)]
struct CheckedModule<'a> {
    crate_short: &'static str,
    name: &'a str,
}

fn validate_shared<'a>(
    workspace: &Workspace,
    entry: &'a SharedEntry,
) -> Result<CheckedModule<'a>, String> {
    if entry.rule.trim().is_empty() {
        return Err(format!(
            "shared module `{}` has an empty rule",
            entry.module
        ));
    }
    let (crate_short, module) = parse_module(&entry.module)?;
    let Some(spec) = find_crate(crate_short) else {
        return Err(format!(
            "shared module `{}` names unknown crate `{crate_short}`",
            entry.module
        ));
    };
    if !workspace.has_top_module(spec.short, module) {
        return Err(format!("shared module `{}` does not exist", entry.module));
    }
    Ok(CheckedModule {
        crate_short: spec.short,
        name: module,
    })
}

fn parse_module(module: &str) -> Result<(&str, &str), String> {
    let mut parts = module.split("::");
    let crate_short = parts.next().unwrap_or_default();
    let name = parts.next().unwrap_or_default();
    if parts.next().is_some() || crate_short.is_empty() || name.is_empty() {
        return Err(format!("module `{module}` is not `<crate>::<module>`"));
    }
    Ok((crate_short, name))
}

fn check_shared_users(
    workspace: &Workspace,
    entry: &SharedEntry,
    target: CheckedModule<'_>,
    findings: &mut Vec<Finding>,
) {
    let actual = actual_users(workspace, target.crate_short, target.name);
    let registered: BTreeSet<&str> = entry.users.iter().map(String::as_str).collect();
    let missing: BTreeSet<&str> = actual
        .iter()
        .map(String::as_str)
        .filter(|user| !registered.contains(user))
        .collect();
    let surplus: BTreeSet<&str> = registered
        .iter()
        .copied()
        .filter(|user| !actual.contains(*user))
        .collect();
    if missing.is_empty() && surplus.is_empty() && actual.len() >= 2 {
        return;
    }
    let message = users_message(&entry.module, &missing, &surplus, actual.len());
    findings.push(register_finding("shared-users", entry.line, message));
}

fn actual_users(workspace: &Workspace, crate_short: &str, module: &str) -> BTreeSet<String> {
    let mut users = BTreeSet::new();
    for reference in &workspace.references {
        if reference.in_test
            || reference.target_crate != crate_short
            || reference.target_module.as_deref() != Some(module)
        {
            continue;
        }
        let Some(source) = reference.from_top.as_deref() else {
            continue;
        };
        if reference.from_crate == crate_short && source == module {
            continue;
        }
        users.insert(format!("{}::{source}", reference.from_crate));
    }
    users
}

fn users_message(
    module: &str,
    missing: &BTreeSet<&str>,
    surplus: &BTreeSet<&str>,
    actual_count: usize,
) -> String {
    let mut parts = Vec::new();
    if !missing.is_empty() {
        parts.push(format!("missing users: {}", join_names(missing)));
    }
    if !surplus.is_empty() {
        parts.push(format!("surplus users: {}", join_names(surplus)));
    }
    if actual_count < 2 {
        parts.push(format!("needs at least two users, found {actual_count}"));
    }
    if missing.is_empty() && surplus.is_empty() {
        return format!("shared module `{module}` {}", parts.join("; "));
    }
    format!(
        "users of shared module `{module}` differ from the code: {}",
        parts.join("; ")
    )
}

fn join_names(names: &BTreeSet<&str>) -> String {
    names.iter().copied().collect::<Vec<_>>().join(", ")
}

fn judge_composer(workspace: &Workspace, config: &Config, findings: &mut Vec<Finding>) {
    let mut seen = BTreeSet::new();
    for entry in &config.composer {
        if !seen.insert(entry.module.as_str()) {
            findings.push(register_finding(
                "composer-unknown",
                entry.line,
                format!("composer `{}` is registered more than once", entry.module),
            ));
            continue;
        }
        if let Err(message) = validate_composer(workspace, entry) {
            findings.push(register_finding("composer-unknown", entry.line, message));
        }
    }
}

fn validate_composer(workspace: &Workspace, entry: &ComposerEntry) -> Result<(), String> {
    if entry.reason.trim().is_empty() {
        return Err(format!("composer `{}` has an empty reason", entry.module));
    }
    let (crate_short, module) = parse_module(&entry.module)?;
    let Some(spec) = find_crate(crate_short) else {
        return Err(format!(
            "composer `{}` names unknown crate `{crate_short}`",
            entry.module
        ));
    };
    if !workspace.has_top_module(spec.short, module) {
        return Err(format!("composer `{}` does not exist", entry.module));
    }
    Ok(())
}

fn register_finding(rule: &'static str, line: Option<usize>, message: String) -> Finding {
    Finding {
        severity: Severity::Error,
        rule,
        file: PathBuf::from("quality/modules.toml"),
        line,
        message,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::check_modules::find_references::Reference;

    use super::*;

    fn reference(
        from: (&'static str, Option<&'static str>),
        target: (&'static str, Option<&'static str>, bool),
    ) -> Reference {
        Reference {
            from_crate: from.0,
            from_top: from.1.map(str::to_owned),
            file: PathBuf::from("x.rs"),
            line: 1,
            in_test: target.2,
            target_crate: target.0,
            target_module: target.1.map(str::to_owned),
            member: vec!["Job".to_owned()],
        }
    }

    #[test]
    fn parse_module_requires_exactly_two_parts() {
        assert_eq!(parse_module("app::run_jobs"), Ok(("app", "run_jobs")));
        assert!(parse_module("bad").is_err());
        assert!(parse_module("app::a::b").is_err());
        assert!(parse_module("::run_jobs").is_err());
        assert!(parse_module("app::").is_err());
    }

    #[test]
    fn actual_users_filter_tests_other_modules_self_and_roots() {
        let workspace = Workspace {
            files: Vec::new(),
            modules: Vec::new(),
            references: vec![
                reference(
                    ("app", Some("find_games")),
                    ("app", Some("run_jobs"), false),
                ),
                reference(
                    ("domain", Some("game_tree")),
                    ("app", Some("run_jobs"), false),
                ),
                reference(("app", Some("save_game")), ("app", Some("run_jobs"), true)),
                reference(
                    ("app", Some("analyse_position")),
                    ("domain", Some("run_jobs"), false),
                ),
                reference(
                    ("app", Some("analyse_position")),
                    ("app", Some("other"), false),
                ),
                reference(("app", Some("run_jobs")), ("app", Some("run_jobs"), false)),
                reference(("app", None), ("app", Some("run_jobs"), false)),
            ],
            globs: Vec::new(),
        };
        let users = actual_users(&workspace, "app", "run_jobs");
        let expected =
            BTreeSet::from(["app::find_games".to_owned(), "domain::game_tree".to_owned()]);
        assert_eq!(users, expected);
    }

    #[test]
    fn users_message_names_differences_and_the_minimum_user_count() {
        let empty: BTreeSet<&str> = BTreeSet::new();
        let one = BTreeSet::from(["app::save_game"]);
        let other = BTreeSet::from(["app::analyse_position"]);
        assert_eq!(
            users_message("app::run_jobs", &empty, &empty, 1),
            "shared module `app::run_jobs` needs at least two users, found 1"
        );
        let missing_only = users_message("app::run_jobs", &one, &empty, 2);
        assert!(missing_only.contains("differ from the code"));
        assert!(missing_only.contains("missing users: app::save_game"));
        assert!(!missing_only.contains("surplus users"));
        assert!(!missing_only.contains("needs at least"));
        let surplus_only = users_message("app::run_jobs", &empty, &other, 2);
        assert!(surplus_only.contains("surplus users: app::analyse_position"));
        assert!(!surplus_only.contains("missing users"));
        let both = users_message("app::run_jobs", &one, &other, 1);
        assert!(both.contains("missing users") && both.contains("surplus users"));
        assert!(both.contains("needs at least two users, found 1"));
    }
}
