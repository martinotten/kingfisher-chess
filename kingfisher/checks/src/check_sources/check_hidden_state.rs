//! Checks for state and public names a reader of a module cannot see.

use std::collections::HashSet;
use std::path::Path;

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Attribute, Item, ItemMacro, ItemMod, ItemStatic, ItemUse, PathSegment, UseTree, Visibility,
};

use super::read_attributes::is_cfg_test;
use super::read_sources::SourceFile;
use crate::report_finding::{Finding, Severity};

/// Returns findings for hidden public items, foreign re-exports and global caches.
pub(super) fn check_hidden_state(file: &SourceFile) -> Vec<Finding> {
    let mut checker = HiddenStateChecker {
        file: &file.relative,
        local: local_names(&file.syntax.items),
        findings: Vec::new(),
    };
    checker.visit_file(&file.syntax);
    checker.findings
}

/// Modules and enums of this file; `pub use` of their contents is not foreign.
fn local_names(items: &[Item]) -> HashSet<String> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Mod(module) => Some(module.ident.to_string()),
            Item::Enum(choice) => Some(choice.ident.to_string()),
            _ => None,
        })
        .collect()
}

struct HiddenStateChecker<'a> {
    file: &'a Path,
    local: HashSet<String>,
    findings: Vec<Finding>,
}

impl HiddenStateChecker<'_> {
    fn push(&mut self, rule: &'static str, line: usize, message: String) {
        self.findings.push(Finding {
            severity: Severity::Error,
            rule,
            file: self.file.to_path_buf(),
            line: Some(line),
            message,
        });
    }

    fn check_reexport(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(path) => self.check_root(&path.ident),
            UseTree::Name(name) => self.check_root(&name.ident),
            UseTree::Rename(rename) => self.check_root(&rename.ident),
            UseTree::Group(group) => group
                .items
                .iter()
                .for_each(|item| self.check_reexport(item)),
            UseTree::Glob(_) => {}
        }
    }

    fn check_root(&mut self, ident: &syn::Ident) {
        let name = ident.to_string();
        let own = matches!(name.as_str(), "crate" | "self" | "super")
            || name.starts_with("kingfisher_")
            || self.local.contains(&name);
        if !own {
            self.push(
                "foreign-export",
                ident.span().start().line,
                format!("do not re-export `{name}`; users import that crate themselves"),
            );
        }
    }
}

impl<'ast> Visit<'ast> for HiddenStateChecker<'_> {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        if module.attrs.iter().any(is_cfg_test) {
            return;
        }
        let outer = module.content.as_ref().map(|(_, items)| {
            let inner = local_names(items);
            std::mem::replace(&mut self.local, inner)
        });
        visit::visit_item_mod(self, module);
        if let Some(outer) = outer {
            self.local = outer;
        }
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        let public = matches!(item.vis, Visibility::Public(_));
        if public && !item.attrs.iter().any(is_cfg_test) {
            self.check_reexport(&item.tree);
        }
        visit::visit_item_use(self, item);
    }

    fn visit_item_static(&mut self, item: &'ast ItemStatic) {
        let mut finder = LockFinder { found: false };
        finder.visit_type(&item.ty);
        if finder.found && !item.attrs.iter().any(is_cfg_test) {
            self.push(
                "global-state",
                item.ident.span().start().line,
                format!(
                    "`{}` keeps changing state for the whole process; give it an owner instead",
                    item.ident
                ),
            );
        }
        visit::visit_item_static(self, item);
    }

    fn visit_item_macro(&mut self, item: &'ast ItemMacro) {
        if item.mac.path.is_ident("thread_local") {
            self.push(
                "global-state",
                item.span().start().line,
                "`thread_local!` hides state; give it an owner instead".to_owned(),
            );
        }
        visit::visit_item_macro(self, item);
    }

    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        let hidden = attr.path().is_ident("doc")
            && attr
                .parse_args::<syn::Ident>()
                .is_ok_and(|ident| ident == "hidden");
        if hidden {
            self.push(
                "hidden-api",
                attr.span().start().line,
                "public items are documented; move test helpers into a `#[cfg(test)]` module"
                    .to_owned(),
            );
        }
    }
}

struct LockFinder {
    found: bool,
}

impl<'ast> Visit<'ast> for LockFinder {
    fn visit_path_segment(&mut self, segment: &'ast PathSegment) {
        let name = segment.ident.to_string();
        self.found |= matches!(name.as_str(), "Mutex" | "RwLock" | "RefCell");
        visit::visit_path_segment(self, segment);
    }
}
