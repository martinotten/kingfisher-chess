//! Names of modules, imports between them and the register of shared modules.

mod find_cycles;
mod find_references;
mod find_split_modules;
mod judge_imports;
mod judge_module_crate;
mod judge_module_path;
mod judge_names;
mod judge_register;
mod read_modules;
mod read_register;

#[cfg(test)]
mod tests;

use std::path::Path;

use crate::report_finding::{CheckError, Finding};

/// Checks every module of the layers against `quality/modules.toml`.
///
/// # Errors
///
/// Returns an error when the workspace cannot be read.
pub fn check_modules(root: &Path) -> Result<Vec<Finding>, CheckError> {
    let config = read_register::read_register(root)?;
    let mut findings = judge_module_crate::judge_module_crates(root)?;
    let mut workspace = read_modules::read_modules(root)?;
    find_references::collect_references(&mut workspace);
    findings.extend(judge_module_path::judge_module_paths(&workspace));
    findings.extend(judge_names::judge_names(&workspace, &config));
    findings.extend(judge_imports::judge_crate_roots(&workspace));
    findings.extend(judge_imports::judge_globs(&workspace));
    findings.extend(judge_imports::judge_flow_imports(&workspace, &config));
    findings.extend(judge_register::judge_register(&workspace, &config));
    findings.extend(find_cycles::find_cycles(&workspace));
    findings.extend(find_split_modules::find_split_modules(&workspace, &config));
    findings.sort_by(|left, right| {
        (
            left.file.as_path(),
            left.line,
            left.rule,
            left.message.as_str(),
        )
            .cmp(&(
                right.file.as_path(),
                right.line,
                right.rule,
                right.message.as_str(),
            ))
    });
    Ok(findings)
}
