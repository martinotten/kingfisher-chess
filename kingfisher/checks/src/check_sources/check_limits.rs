//! Checks that production code does not switch off the size and complexity limits.

use std::path::Path;

use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, ItemMod, Meta, Token};

use super::read_attributes::{is_cfg_attr, is_cfg_test, is_lint_suppression, meta_path};
use super::read_sources::SourceFile;
use crate::report_finding::{Finding, Severity};

const LIMITS: [&str; 5] = [
    "cognitive_complexity",
    "excessive_nesting",
    "too_many_arguments",
    "too_many_lines",
    "type_complexity",
];

/// Returns a finding for every limit that production code allows itself to break.
pub(super) fn check_limits(file: &SourceFile) -> Vec<Finding> {
    let mut checker = LimitChecker {
        file: &file.relative,
        findings: Vec::new(),
    };
    checker.visit_file(&file.syntax);
    checker.findings
}

struct LimitChecker<'a> {
    file: &'a Path,
    findings: Vec<Finding>,
}

impl LimitChecker<'_> {
    fn inspect(&mut self, meta: &Meta) {
        let path = meta_path(meta);
        if !is_lint_suppression(path) && !is_cfg_attr(path) {
            return;
        }
        let Meta::List(list) = meta else {
            return;
        };
        let Ok(items) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        else {
            return;
        };
        for item in &items {
            self.report_limit(item);
            self.inspect(item);
        }
    }

    fn report_limit(&mut self, lint: &Meta) {
        let Some(name) = meta_path(lint).segments.last() else {
            return;
        };
        let name = name.ident.to_string();
        if LIMITS.contains(&name.as_str()) {
            self.findings.push(Finding {
                severity: Severity::Error,
                rule: "limit-switched-off",
                file: self.file.to_path_buf(),
                line: Some(lint.span().start().line),
                message: format!("`{name}` is binding outside tests; split the code instead"),
            });
        }
    }
}

impl<'ast> Visit<'ast> for LimitChecker<'_> {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        if !module.attrs.iter().any(is_cfg_test) {
            visit::visit_item_mod(self, module);
        }
    }

    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        self.inspect(&attr.meta);
    }
}
