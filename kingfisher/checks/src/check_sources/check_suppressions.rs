//! Checks lint suppressions and mutation skips.

use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Attribute, Meta, Token};

use super::read_attributes::{
    has_reason, is_cfg_attr, is_lint_suppression, is_mutants_skip, meta_path,
};
use super::read_sources::SourceFile;
use crate::report_finding::{Finding, Severity};

/// Returns findings for suppressions without reasons and uncommented mutation skips.
pub(super) fn check_suppressions(file: &SourceFile) -> Vec<Finding> {
    let lines: Vec<&str> = file.source.lines().collect();
    let mut checker = SuppressionChecker {
        file: &file.relative,
        lines: &lines,
        findings: Vec::new(),
    };
    checker.visit_file(&file.syntax);
    checker.findings
}

struct SuppressionChecker<'a> {
    file: &'a std::path::Path,
    lines: &'a [&'a str],
    findings: Vec<Finding>,
}

impl SuppressionChecker<'_> {
    fn push(&mut self, line: usize, message: String) {
        self.findings.push(Finding {
            severity: Severity::Error,
            rule: "suppression",
            file: self.file.to_path_buf(),
            line: Some(line),
            message,
        });
    }

    fn inspect_meta(&mut self, meta: &Meta, line: usize) {
        let path = meta_path(meta);
        if is_lint_suppression(path) {
            if !has_reason(meta) {
                self.push(
                    line,
                    "add `reason = \"...\"` with at least 10 characters to this lint attribute"
                        .to_owned(),
                );
            }
        } else if is_cfg_attr(path) {
            self.inspect_cfg_attr(meta, line);
        } else if is_mutants_skip(path) && !has_comment_above(self.lines, line) {
            self.push(
                line,
                "add a comment directly above `#[mutants::skip]` explaining the skip".to_owned(),
            );
        }
    }

    fn inspect_cfg_attr(&mut self, meta: &Meta, line: usize) {
        let Meta::List(list) = meta else {
            return;
        };
        let Ok(items) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        else {
            return;
        };
        for item in items.iter().skip(1) {
            self.inspect_meta(item, line);
        }
    }
}

impl<'ast> Visit<'ast> for SuppressionChecker<'_> {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        let line = attr.span().start().line;
        self.inspect_meta(&attr.meta, line);
    }
}

fn has_comment_above(lines: &[&str], line: usize) -> bool {
    if line < 2 {
        return false;
    }
    lines
        .get(line - 2)
        .is_some_and(|text| is_comment_line(text))
}

fn is_comment_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with("*/")
        || trimmed.starts_with("* ")
}
