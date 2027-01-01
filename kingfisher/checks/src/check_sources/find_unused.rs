//! Finds public items that only tests use.
//!
//! The compiler reports unused private items only: what is public might be used by
//! another crate. Here all crates are known. Names are compared without their types, so
//! an unused method may hide behind another one of the same name, but what is reported
//! is never mentioned by the program.

use std::collections::HashSet;
use std::path::PathBuf;

use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};
use syn::{
    Attribute, ExprMethodCall, Ident, ImplItemFn, Item, ItemImpl, ItemUse, Macro, PathSegment,
    TraitItemFn, Visibility,
};

use super::read_attributes::is_cfg_test;
use super::read_sources::SourceFile;
use crate::report_finding::{Finding, Severity};

/// Returns a finding for every public item the program never mentions.
pub(super) fn find_unused(files: &[SourceFile], test_only: &HashSet<PathBuf>) -> Vec<Finding> {
    let mut names = NameCollector::default();
    for file in files.iter().filter(|file| !test_only.contains(&file.path)) {
        names.file = file.relative.clone();
        names.visit_file(&file.syntax);
    }
    let NameCollector { used, offered, .. } = names;
    let unused = offered
        .into_iter()
        .filter(|item| !used.contains(&item.name));
    unused.map(OfferedItem::into_finding).collect()
}

struct OfferedItem {
    name: String,
    file: PathBuf,
    line: usize,
}

impl OfferedItem {
    fn into_finding(self) -> Finding {
        Finding {
            severity: Severity::Error,
            rule: "unused-public",
            file: self.file,
            line: Some(self.line),
            message: format!(
                "the program never uses `{}`; remove it or move it to the tests that need it",
                self.name
            ),
        }
    }
}

#[derive(Default)]
struct NameCollector {
    file: PathBuf,
    used: HashSet<String>,
    offered: Vec<OfferedItem>,
}

impl NameCollector {
    fn offer(&mut self, name: &Ident) {
        self.offered.push(OfferedItem {
            name: name.to_string(),
            file: self.file.clone(),
            line: name.span().start().line,
        });
    }

    /// The contents of macros and attributes are not parsed any further.
    fn read_tokens(&mut self, tokens: TokenStream) {
        for token in tokens {
            match token {
                TokenTree::Ident(name) => drop(self.used.insert(name.to_string())),
                TokenTree::Group(group) => self.read_tokens(group.stream()),
                TokenTree::Literal(text) => self.read_text(text.to_string().trim_matches('"')),
                TokenTree::Punct(_) => {}
            }
        }
    }

    /// Reads `path::to::module` in attributes and `{NAME}` in formatted texts.
    fn read_text(&mut self, text: &str) {
        let is_path = |char: char| is_name(char) || char == ':';
        if text.chars().all(is_path) {
            let names = text.split("::").map(str::to_owned);
            self.used.extend(names);
        }
        for part in text.split('{').skip(1) {
            let name = part.split(|char| !is_name(char)).next();
            self.used.extend(name.map(str::to_owned));
        }
    }
}

fn is_name(char: char) -> bool {
    char.is_alphanumeric() || char == '_'
}

impl<'ast> Visit<'ast> for NameCollector {
    fn visit_item(&mut self, item: &'ast Item) {
        if attributes(item).iter().any(is_cfg_test) {
            return;
        }
        if let Some(name) = public_name(item) {
            self.offer(name);
        }
        visit::visit_item(self, item);
    }

    /// Passing a name on is not a use.
    fn visit_item_use(&mut self, _: &'ast ItemUse) {}

    /// Giving a type methods is not a use of the type.
    fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
        if let Some((_, path, _)) = &item.trait_ {
            self.visit_path(path);
        }
        for member in &item.items {
            self.visit_impl_item(member);
        }
    }

    fn visit_impl_item_fn(&mut self, method: &'ast ImplItemFn) {
        if method.attrs.iter().any(is_cfg_test) {
            return;
        }
        if is_public(&method.vis) {
            self.offer(&method.sig.ident);
        }
        visit::visit_impl_item_fn(self, method);
    }

    fn visit_trait_item_fn(&mut self, method: &'ast TraitItemFn) {
        self.offer(&method.sig.ident);
        visit::visit_trait_item_fn(self, method);
    }

    fn visit_path_segment(&mut self, segment: &'ast PathSegment) {
        self.used.insert(segment.ident.to_string());
        visit::visit_path_segment(self, segment);
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        self.used.insert(call.method.to_string());
        visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, call: &'ast Macro) {
        self.read_tokens(call.tokens.clone());
        visit::visit_macro(self, call);
    }

    fn visit_attribute(&mut self, attribute: &'ast Attribute) {
        // A comment that names an item does not use it.
        if let Ok(list) = attribute.meta.require_list() {
            self.read_tokens(list.tokens.clone());
        }
    }
}

fn attributes(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        _ => &[],
    }
}

fn public_name(item: &Item) -> Option<&Ident> {
    let (visibility, name) = match item {
        Item::Const(item) => (&item.vis, &item.ident),
        Item::Enum(item) => (&item.vis, &item.ident),
        Item::Fn(item) => (&item.vis, &item.sig.ident),
        Item::Static(item) => (&item.vis, &item.ident),
        Item::Struct(item) => (&item.vis, &item.ident),
        Item::Trait(item) => (&item.vis, &item.ident),
        Item::Type(item) => (&item.vis, &item.ident),
        _ => return None,
    };
    is_public(visibility).then_some(name)
}

/// The compiler watches over everything that stays inside its crate.
const fn is_public(visibility: &Visibility) -> bool {
    matches!(visibility, Visibility::Public(_))
}
