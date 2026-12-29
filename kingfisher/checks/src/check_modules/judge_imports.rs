//! Checks crate roots, glob imports and imports between flows.

use syn::spanned::Spanned;

use crate::report_finding::{Finding, Severity};

use super::define_model::{
    Config, GlobUse, ModuleKind, Reference, Workspace, find_crate, is_workspace_lib,
};

/// Checks that every `lib.rs` only declares modules.
pub(crate) fn judge_crate_roots(workspace: &Workspace) -> Vec<Finding> {
    let mut findings = Vec::new();
    for file in &workspace.files {
        if !file.base_path.is_empty() || !is_lib_rs(file.rel_path.as_path()) {
            continue;
        }
        if !checks_imports(file.crate_short) {
            continue;
        }
        for item in &file.syntax.items {
            if is_mod_declaration(item) {
                continue;
            }
            findings.push(Finding {
                severity: Severity::Error,
                rule: "crate-root",
                file: file.rel_path.clone(),
                line: Some(item.span().start().line),
                message: "`lib.rs` may hold only docs, attributes and `mod` declarations \
                          without a body; move items and re-exports into a flow module"
                    .to_owned(),
            });
        }
    }
    findings
}

/// Checks that no code imports a crate or `crate::...` with a glob.
pub(crate) fn judge_globs(workspace: &Workspace) -> Vec<Finding> {
    let mut findings = Vec::new();
    for glob in &workspace.globs {
        if !checks_imports(glob.crate_short) {
            continue;
        }
        if let Some(message) = glob_problem(glob) {
            findings.push(Finding {
                severity: Severity::Error,
                rule: "glob-import",
                file: glob.file.clone(),
                line: Some(glob.line),
                message,
            });
        }
    }
    findings
}

/// Checks that each flow only reaches allowed modules.
pub(crate) fn judge_flow_imports(workspace: &Workspace, config: &Config) -> Vec<Finding> {
    let mut findings = Vec::new();
    for reference in &workspace.references {
        if !checks_imports(reference.from_crate) {
            continue;
        }
        let Some(source) = reference.from_top.as_deref() else {
            continue;
        };
        if let Some(message) = flow_problem(reference, source, config) {
            findings.push(Finding {
                severity: Severity::Error,
                rule: "flow-import",
                file: reference.file.clone(),
                line: Some(reference.line),
                message,
            });
        }
    }
    findings
}

fn checks_imports(crate_short: &str) -> bool {
    find_crate(crate_short).is_some_and(|spec| spec.check_imports)
}

fn is_lib_rs(path: &std::path::Path) -> bool {
    path.file_name().and_then(|name| name.to_str()) == Some("lib.rs")
}

fn is_mod_declaration(item: &syn::Item) -> bool {
    matches!(item, syn::Item::Mod(module) if module.content.is_none())
}

fn glob_problem(glob: &GlobUse) -> Option<String> {
    let first = glob.segments.first()?;
    if first == "crate" {
        return Some(
            "glob import from `crate::...` hides which flow is used; import the names explicitly"
                .to_owned(),
        );
    }
    if is_workspace_lib(first) {
        return Some(format!(
            "glob import from workspace crate `{first}` hides which flow is used; \
             import the flow and its names explicitly"
        ));
    }
    if first == "super" && !glob.in_test {
        return Some(
            "`use super::*` is only allowed inside a `#[cfg(test)]` module or a `tests` file"
                .to_owned(),
        );
    }
    None
}

struct FlowSource<'a> {
    reference: &'a Reference,
    source: &'a str,
    source_kind: ModuleKind,
}

impl FlowSource<'_> {
    fn label(&self) -> String {
        format!("{}::{}", self.reference.from_crate, self.source)
    }

    fn target_problem(&self, target: &str, target_kind: ModuleKind) -> Option<String> {
        let source_label = self.label();
        let target_label = format!("{}::{target}", self.reference.target_crate);
        if self.reference.from_crate == self.reference.target_crate {
            return (target_kind != ModuleKind::Shared).then(|| {
                format!(
                    "`{source_label}` may import only shared modules in its own crate, \
                     not `{target_label}`"
                )
            });
        }
        if target_kind == ModuleKind::Shared {
            return None;
        }
        let same_flow = self.source_kind == ModuleKind::Flow
            && target_kind == ModuleKind::Flow
            && target == self.source;
        if same_flow {
            return None;
        }
        Some(format!(
            "`{source_label}` may import only its same-named flow `{}` or shared modules \
             from another crate, not `{target_label}`",
            self.source
        ))
    }
}

fn flow_problem(reference: &Reference, source: &str, config: &Config) -> Option<String> {
    let source_kind = config.kind(reference.from_crate, source);
    let flow_source = FlowSource {
        reference,
        source,
        source_kind,
    };
    let Some(target) = reference.target_module.as_deref() else {
        return Some(format!(
            "`{}` refers to the crate root of `{}`; name the flow it reaches into",
            flow_source.label(),
            reference.target_crate
        ));
    };
    if reference.from_crate == reference.target_crate && target == source {
        return None;
    }
    let target_kind = config.kind(reference.target_crate, target);
    let target_label = format!("{}::{target}", reference.target_crate);
    if target_kind == ModuleKind::Composer && source_kind != ModuleKind::Composer {
        return Some(format!(
            "`{}` must not import composer `{target_label}`; \
             only another composer or desktop brings composers together",
            flow_source.label()
        ));
    }
    if source_kind == ModuleKind::Composer {
        return None;
    }
    flow_source.target_problem(target, target_kind)
}

#[cfg(test)]
mod test_private {
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    use super::super::define_model::{ComposerEntry, SharedEntry};

    use super::*;

    fn config() -> Config {
        Config {
            verbs: BTreeSet::new(),
            forbidden: BTreeSet::new(),
            roles: BTreeSet::new(),
            shared: vec![
                SharedEntry {
                    module: "app::run_jobs".to_owned(),
                    rule: "x".to_owned(),
                    users: Vec::new(),
                    line: None,
                },
                SharedEntry {
                    module: "domain::game_tree".to_owned(),
                    rule: "x".to_owned(),
                    users: Vec::new(),
                    line: None,
                },
            ],
            composer: vec![
                ComposerEntry {
                    module: "ui::show_settings".to_owned(),
                    reason: "x".to_owned(),
                    line: None,
                },
                ComposerEntry {
                    module: "ui::find_settings".to_owned(),
                    reason: "x".to_owned(),
                    line: None,
                },
            ],
        }
    }

    fn reference(
        from: (&'static str, &'static str),
        target: (&'static str, Option<&'static str>),
    ) -> Reference {
        Reference {
            from_crate: from.0,
            from_top: Some(from.1.to_owned()),
            file: PathBuf::from("x.rs"),
            line: 1,
            in_test: false,
            target_crate: target.0,
            target_module: target.1.map(str::to_owned),
            member: Vec::new(),
        }
    }

    fn glob(segments: &[&str], in_test: bool) -> GlobUse {
        GlobUse {
            crate_short: "app",
            file: PathBuf::from("x.rs"),
            line: 1,
            in_test,
            segments: segments.iter().map(|part| (*part).to_owned()).collect(),
        }
    }

    #[test]
    fn helpers_recognize_roots_modules_and_crates() {
        assert!(checks_imports("app"));
        assert!(!checks_imports("desktop"));
        assert!(!checks_imports("checks"));
        assert!(is_lib_rs(Path::new("crates/app/src/lib.rs")));
        assert!(!is_lib_rs(Path::new("crates/app/src/main.rs")));
        let file = syn::parse_file("mod find_games;\nmod save_game {}\nstruct Thing;\nfn f() {}\n")
            .expect("parse file");
        assert!(is_mod_declaration(&file.items[0]));
        assert!(!is_mod_declaration(&file.items[1]));
        assert!(!is_mod_declaration(&file.items[2]));
    }

    #[test]
    fn glob_problem_reports_each_forbidden_glob_only() {
        assert!(
            glob_problem(&glob(&["crate", "find_games"], false))
                .unwrap()
                .contains("crate::...")
        );
        assert!(
            glob_problem(&glob(&["kingfisher_domain", "find_games"], false))
                .unwrap()
                .contains("workspace crate")
        );
        assert!(
            glob_problem(&glob(&["super"], false))
                .unwrap()
                .contains("super::*")
        );
        assert!(glob_problem(&glob(&["super"], true)).is_none());
        assert!(glob_problem(&glob(&["self", "find_games"], false)).is_none());
    }

    #[test]
    fn target_problem_covers_same_crate_same_flow_and_shared_targets() {
        let local = reference(("app", "find_games"), ("app", Some("save_game")));
        let source = FlowSource {
            reference: &local,
            source: "find_games",
            source_kind: ModuleKind::Flow,
        };
        let message = source
            .target_problem("save_game", ModuleKind::Flow)
            .expect("local flow error");
        assert!(message.contains("only shared modules") && message.contains("app::find_games"));
        assert!(
            source
                .target_problem("run_jobs", ModuleKind::Shared)
                .is_none()
        );
        let cross = reference(("app", "find_games"), ("domain", Some("save_game")));
        let source = FlowSource {
            reference: &cross,
            source: "find_games",
            source_kind: ModuleKind::Flow,
        };
        assert!(
            source
                .target_problem("save_game", ModuleKind::Flow)
                .unwrap()
                .contains("same-named flow")
        );
        assert!(
            source
                .target_problem("find_games", ModuleKind::Flow)
                .is_none()
        );
        assert!(
            source
                .target_problem("game_tree", ModuleKind::Shared)
                .is_none()
        );
        let shared = reference(("app", "run_jobs"), ("domain", Some("run_jobs")));
        let source = FlowSource {
            reference: &shared,
            source: "run_jobs",
            source_kind: ModuleKind::Shared,
        };
        assert!(
            source
                .target_problem("run_jobs", ModuleKind::Flow)
                .is_some()
        );
    }

    #[test]
    fn flow_problem_handles_roots_self_shared_and_cross_crate_flows() {
        let config = config();
        let root = reference(("app", "find_games"), ("domain", None));
        let message = flow_problem(&root, "find_games", &config).expect("crate root error");
        assert!(message.contains("crate root") && message.contains("app::find_games"));
        let self_ref = reference(("app", "find_games"), ("app", Some("find_games")));
        assert!(flow_problem(&self_ref, "find_games", &config).is_none());
        let same_name = reference(("app", "find_games"), ("domain", Some("find_games")));
        assert!(flow_problem(&same_name, "find_games", &config).is_none());
        let other = reference(("app", "find_games"), ("domain", Some("save_game")));
        assert!(
            flow_problem(&other, "find_games", &config)
                .unwrap()
                .contains("same-named flow")
        );
        let shared = reference(("app", "find_games"), ("app", Some("run_jobs")));
        assert!(flow_problem(&shared, "find_games", &config).is_none());
    }

    #[test]
    fn flow_problem_guards_composers() {
        let config = config();
        let flow_to_composer = reference(("app", "find_games"), ("ui", Some("show_settings")));
        let message =
            flow_problem(&flow_to_composer, "find_games", &config).expect("composer error");
        assert!(message.contains("composer"));
        let composer_to_flow = reference(("ui", "show_settings"), ("app", Some("run_jobs")));
        assert!(flow_problem(&composer_to_flow, "show_settings", &config).is_none());
        let composer_to_composer =
            reference(("ui", "show_settings"), ("ui", Some("find_settings")));
        assert!(flow_problem(&composer_to_composer, "show_settings", &config).is_none());
        let shared_to_composer = reference(("app", "run_jobs"), ("ui", Some("show_settings")));
        let message =
            flow_problem(&shared_to_composer, "run_jobs", &config).expect("composer error");
        assert!(message.contains("composer"));
    }
}
