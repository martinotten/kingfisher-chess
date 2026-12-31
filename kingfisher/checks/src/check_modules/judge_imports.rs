//! Checks crate roots, glob imports and imports between flows.

use syn::spanned::Spanned;

use crate::report_finding::{Finding, Severity};

use super::find_references::{GlobUse, Reference};
use super::read_modules::{Workspace, find_crate, is_workspace_lib};
use super::read_register::{Config, ModuleKind};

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
