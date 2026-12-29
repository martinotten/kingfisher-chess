//! Rejects ways to include or relocate source files behind the module check.

use std::path::{Path, PathBuf};

use proc_macro2::{TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::visit::Visit;

use crate::report_finding::{Finding, Severity};

use super::read_modules::Workspace;

/// Reports `#[path]` module attributes and `include!` macros in every crate.
pub(crate) fn judge_module_paths(workspace: &Workspace) -> Vec<Finding> {
    let mut findings = Vec::new();
    for file in &workspace.files {
        let mut visitor = PathVisitor {
            file: &file.rel_path,
            findings: Vec::new(),
        };
        visitor.visit_file(&file.syntax);
        findings.extend(visitor.findings);
    }
    findings
}

struct PathVisitor<'a> {
    file: &'a Path,
    findings: Vec<Finding>,
}

impl PathVisitor<'_> {
    fn push(&mut self, line: usize, message: String) {
        self.findings.push(Finding {
            severity: Severity::Error,
            rule: "module-path",
            file: PathBuf::from(self.file),
            line: Some(line),
            message,
        });
    }
}

impl<'ast> Visit<'ast> for PathVisitor<'_> {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        for attribute in &item.attrs {
            if attribute_has_path(attribute) {
                self.push(
                    attribute.span().start().line,
                    "`#[path]` puts a file into another module behind the check; \
                     name the file like its module instead"
                        .to_owned(),
                );
            }
        }
        syn::visit::visit_item_mod(self, item);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if is_include_macro(mac) {
            self.push(
                mac.path.span().start().line,
                "`include!` puts source into another module behind the check; \
                 make it a module file instead"
                    .to_owned(),
            );
        }
        syn::visit::visit_macro(self, mac);
    }
}

fn is_include_macro(mac: &syn::Macro) -> bool {
    mac.path
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "include")
}

fn attribute_has_path(attribute: &syn::Attribute) -> bool {
    if attribute.path().is_ident("path") {
        return true;
    }
    let syn::Meta::List(list) = &attribute.meta else {
        return false;
    };
    list.path.is_ident("cfg_attr") && tokens_have_path_assignment(list.tokens.clone())
}

fn tokens_have_path_assignment(stream: TokenStream) -> bool {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    for pair in tokens.windows(2) {
        if let [TokenTree::Ident(ident), TokenTree::Punct(punct)] = pair
            && ident == "path"
            && punct.as_char() == '='
        {
            return true;
        }
    }
    for token in tokens {
        if let TokenTree::Group(group) = token
            && tokens_have_path_assignment(group.stream())
        {
            return true;
        }
    }
    false
}
