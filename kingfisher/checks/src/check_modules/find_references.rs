//! Finds every path that can refer to a module, including paths inside macros.

use std::path::{Path, PathBuf};

use proc_macro2::{TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::visit::Visit;

use super::read_modules::{SourceFile, Workspace, crate_short_from_lib};

mod find_paths;

use find_paths::{
    Resolved, collect_macro_path, is_cfg_test_attribute, is_root_name, literal_path_segments,
    path_segments_from_text, resolve_segments,
};

/// A reference from code to a module or an item inside one.
#[derive(Clone, Debug)]
pub(crate) struct Reference {
    pub(crate) from_crate: &'static str,
    pub(crate) from_top: Option<String>,
    pub(crate) file: PathBuf,
    pub(crate) line: usize,
    pub(crate) in_test: bool,
    pub(crate) target_crate: &'static str,
    pub(crate) target_module: Option<String>,
    pub(crate) member: Vec<String>,
}

/// A glob import use tree, kept so the glob rule can inspect its path.
#[derive(Clone, Debug)]
pub(crate) struct GlobUse {
    pub(crate) crate_short: &'static str,
    pub(crate) file: PathBuf,
    pub(crate) line: usize,
    pub(crate) in_test: bool,
    pub(crate) segments: Vec<String>,
}

/// Walks all source files and stores the references they contain.
pub(crate) fn collect_references(workspace: &mut Workspace) {
    let mut references = Vec::new();
    let mut globs = Vec::new();
    for file in &workspace.files {
        let mut visitor = RefVisitor::new(file);
        visitor.visit_file(&file.syntax);
        references.extend(visitor.references);
        globs.extend(visitor.globs);
    }
    workspace.references = references;
    workspace.globs = globs;
}

struct RefVisitor<'a> {
    crate_short: &'static str,
    file: &'a Path,
    module_path: Vec<String>,
    in_test: bool,
    references: Vec<Reference>,
    globs: Vec<GlobUse>,
}

impl<'a> RefVisitor<'a> {
    fn new(file: &'a SourceFile) -> Self {
        Self {
            crate_short: file.crate_short,
            file: &file.rel_path,
            module_path: file.base_path.clone(),
            in_test: file.is_tests_file,
            references: Vec::new(),
            globs: Vec::new(),
        }
    }

    fn record_raw(&mut self, segments: &[String], line: usize) {
        self.record_with_root(segments, line, false);
    }

    fn record_use(&mut self, segments: &[String], line: usize) {
        self.record_with_root(segments, line, true);
    }

    fn record_extern_crate(&mut self, name: &str, line: usize) {
        if crate_short_from_lib(name).is_some() {
            self.record_with_root(&[name.to_owned()], line, true);
        }
    }

    fn record_with_root(&mut self, segments: &[String], line: usize, allow_root: bool) {
        let site = RefSite {
            file: self.file,
            line,
            in_test: self.in_test,
            allow_root,
        };
        if let Some(reference) =
            build_reference(self.crate_short, &self.module_path, &site, segments)
        {
            self.references.push(reference);
        }
    }

    fn expand_use_tree(&mut self, tree: &syn::UseTree, prefix: &mut Vec<String>) {
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.expand_use_tree(&path.tree, prefix);
                prefix.pop();
            }
            syn::UseTree::Name(name) => {
                let mut segments = prefix.clone();
                if name.ident != "self" {
                    segments.push(name.ident.to_string());
                }
                self.record_use(&segments, name.ident.span().start().line);
            }
            syn::UseTree::Rename(rename) => {
                let mut segments = prefix.clone();
                if rename.ident != "self" {
                    segments.push(rename.ident.to_string());
                }
                self.record_use(&segments, rename.ident.span().start().line);
            }
            syn::UseTree::Glob(_) => {
                let line = tree.span().start().line;
                self.globs.push(GlobUse {
                    crate_short: self.crate_short,
                    file: self.file.to_path_buf(),
                    line,
                    in_test: self.in_test,
                    segments: prefix.clone(),
                });
                self.record_use(prefix.as_slice(), line);
            }
            syn::UseTree::Group(group) => {
                for item in &group.items {
                    self.expand_use_tree(item, prefix);
                }
            }
        }
    }

    fn scan_tokens(&mut self, stream: TokenStream) {
        self.scan_tokens_flagged(stream, false);
    }

    fn scan_attribute_tokens(&mut self, stream: TokenStream) {
        self.scan_tokens_flagged(stream, true);
    }

    fn scan_literal(&mut self, literal: &proc_macro2::Literal) {
        if let Some(segments) = literal_path_segments(literal) {
            self.record_raw(&segments, literal.span().start().line);
        }
    }

    fn scan_tokens_flagged(&mut self, stream: TokenStream, scan_strings: bool) {
        let tokens: Vec<TokenTree> = stream.into_iter().collect();
        let mut rest = tokens.as_slice();
        while let Some((token, tail)) = rest.split_first() {
            match token {
                TokenTree::Group(group) => {
                    self.scan_tokens_flagged(group.stream(), scan_strings);
                    rest = tail;
                }
                TokenTree::Ident(ident) if is_root_name(&ident.to_string()) => {
                    let (segments, consumed) = collect_macro_path(ident, rest);
                    self.record_raw(&segments, ident.span().start().line);
                    rest = rest.get(consumed.max(1)..).unwrap_or(&[]);
                }
                TokenTree::Literal(literal) if scan_strings => {
                    self.scan_literal(literal);
                    rest = tail;
                }
                _ => rest = tail,
            }
        }
    }
}

impl<'ast> Visit<'ast> for RefVisitor<'_> {
    fn visit_attribute(&mut self, attribute: &'ast syn::Attribute) {
        if attribute.path().is_ident("doc") {
            return;
        }
        let segments: Vec<String> = attribute
            .path()
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        self.record_raw(&segments, attribute.path().span().start().line);
        match &attribute.meta {
            syn::Meta::List(list) => self.scan_attribute_tokens(list.tokens.clone()),
            syn::Meta::NameValue(value) => {
                if let syn::Expr::Lit(expr) = &value.value
                    && let syn::Lit::Str(lit) = &expr.lit
                    && let Some(segments) = path_segments_from_text(&lit.value())
                {
                    self.record_raw(&segments, lit.span().start().line);
                }
            }
            syn::Meta::Path(_) => {}
        }
    }

    fn visit_item(&mut self, item: &'ast syn::Item) {
        let was_test = self.in_test;
        self.in_test = was_test || item_is_cfg_test(item);
        let pushed = push_module_path(self, item);
        syn::visit::visit_item(self, item);
        if pushed {
            self.module_path.pop();
        }
        self.in_test = was_test;
    }

    fn visit_item_extern_crate(&mut self, item: &'ast syn::ItemExternCrate) {
        self.record_extern_crate(&item.ident.to_string(), item.ident.span().start().line);
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        let mut prefix = Vec::new();
        self.expand_use_tree(&item.tree, &mut prefix);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let segments: Vec<String> = path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        self.record_raw(&segments, path.span().start().line);
        syn::visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let segments: Vec<String> = mac
            .path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        self.record_raw(&segments, mac.path.span().start().line);
        self.scan_tokens(mac.tokens.clone());
    }
}

fn push_module_path(visitor: &mut RefVisitor<'_>, item: &syn::Item) -> bool {
    let syn::Item::Mod(module) = item else {
        return false;
    };
    if module.content.is_none() {
        return false;
    }
    visitor.module_path.push(module.ident.to_string());
    true
}

macro_rules! item_attrs {
    ($item:expr; $($variant:ident),+ $(,)?) => {
        match $item {
            $(syn::Item::$variant(item) => &item.attrs,)+
            _ => &[],
        }
    };
}

fn item_is_cfg_test(item: &syn::Item) -> bool {
    let attrs: &[syn::Attribute] = item_attrs!(
        item;
        Const,
        Enum,
        ExternCrate,
        Fn,
        ForeignMod,
        Impl,
        Macro,
        Mod,
        Static,
        Struct,
        Trait,
        TraitAlias,
        Type,
        Union,
        Use,
    );
    attrs.iter().any(is_cfg_test_attribute)
}

struct RefSite<'a> {
    file: &'a Path,
    line: usize,
    in_test: bool,
    allow_root: bool,
}

fn build_reference(
    from_crate: &'static str,
    from_path: &[String],
    site: &RefSite<'_>,
    segments: &[String],
) -> Option<Reference> {
    let resolved = resolve_segments(from_crate, from_path, segments)?;
    let (target_crate, rest) = match resolved {
        Resolved::Local(rest) => (from_crate, rest),
        Resolved::External(short, rest) => (short, rest),
    };
    if rest.is_empty() && target_crate == from_crate && !site.allow_root {
        return None;
    }
    let target_module = rest.first().cloned();
    let member = rest.iter().skip(1).cloned().collect();
    Some(Reference {
        from_crate,
        from_top: from_path.first().cloned(),
        file: site.file.to_path_buf(),
        line: site.line,
        in_test: site.in_test,
        target_crate,
        target_module,
        member,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::find_paths::next_path_segment;
    use super::*;

    fn segs(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    fn visitor() -> RefVisitor<'static> {
        RefVisitor {
            crate_short: "app",
            file: Path::new("crates/app/src/find_games.rs"),
            module_path: segs(&["find_games"]),
            in_test: false,
            references: Vec::new(),
            globs: Vec::new(),
        }
    }

    fn first_attr(source: &str) -> syn::Attribute {
        let file = syn::parse_file(source).expect("parse source");
        let item = file.items.into_iter().next().expect("one item");
        let syn::Item::Fn(item) = item else {
            panic!("expected a function");
        };
        item.attrs.into_iter().next().expect("one attribute")
    }

    fn local(result: Option<Resolved>) -> Vec<String> {
        match result {
            Some(Resolved::Local(path)) => path,
            _ => Vec::new(),
        }
    }

    #[test]
    fn resolve_segments_handles_crate_self_super_and_libraries() {
        let from = segs(&["find_games", "find_inner"]);
        assert_eq!(
            local(resolve_segments(
                "app",
                &from,
                &segs(&["crate", "other", "X"])
            )),
            segs(&["other", "X"])
        );
        assert_eq!(
            local(resolve_segments(
                "app",
                &from,
                &segs(&["self", "sub", "Item"])
            )),
            segs(&["find_games", "find_inner", "sub", "Item"])
        );
        assert_eq!(
            local(resolve_segments("app", &from, &segs(&["super", "other"]))),
            segs(&["find_games", "other"])
        );
        assert_eq!(
            local(resolve_segments(
                "app",
                &from,
                &segs(&["super", "super", "other"])
            )),
            segs(&["other"])
        );
        assert!(resolve_segments("app", &from, &[]).is_none());
        assert!(resolve_segments("app", &from, &segs(&["std", "vec"])).is_none());
    }

    #[test]
    fn resolve_segments_recognizes_own_and_other_crates() {
        let from = segs(&["find_games"]);
        let own = resolve_segments("app", &from, &segs(&["kingfisher_app", "save_game"]));
        let other = resolve_segments(
            "app",
            &from,
            &segs(&["kingfisher_domain", "game_tree", "X"]),
        );
        assert!(matches!(own, Some(Resolved::Local(path)) if path == segs(&["save_game"])));
        assert!(matches!(
            other,
            Some(Resolved::External("domain", path)) if path == segs(&["game_tree", "X"])
        ));
    }

    #[test]
    fn build_reference_keeps_module_and_member_paths() {
        let site = RefSite {
            file: Path::new("crates/app/src/find_games.rs"),
            line: 7,
            in_test: false,
            allow_root: false,
        };
        let from = segs(&["find_games"]);
        assert!(build_reference("app", &from, &site, &segs(&["crate"])).is_none());
        let local = build_reference("app", &from, &site, &segs(&["crate", "save_game", "Thing"]))
            .expect("local reference");
        assert_eq!(local.target_crate, "app");
        assert_eq!(local.target_module.as_deref(), Some("save_game"));
        assert_eq!(local.member, segs(&["Thing"]));
        assert_eq!(local.from_top.as_deref(), Some("find_games"));
        assert_eq!(local.line, 7);
        let root = build_reference("app", &from, &site, &segs(&["kingfisher_domain"]))
            .expect("crate root reference");
        assert_eq!(root.target_crate, "domain");
        assert!(root.target_module.is_none());
    }

    #[test]
    fn root_names_are_recognized() {
        for (name, expected) in [
            ("crate", true),
            ("super", true),
            ("self", true),
            ("kingfisher_domain", true),
            ("kingfisher_unknown", true),
            ("find_games", false),
        ] {
            assert_eq!(is_root_name(name), expected, "{name}");
        }
    }

    #[test]
    fn cfg_test_attributes_are_recognized() {
        for (source, expected) in [
            ("#[cfg(test)] fn f() {}", true),
            ("#[cfg(all(test, unix))] fn f() {}", true),
            ("#[cfg(unix)] fn f() {}", false),
            ("#[inline] fn f() {}", false),
        ] {
            assert_eq!(
                is_cfg_test_attribute(&first_attr(source)),
                expected,
                "{source}"
            );
        }
    }

    #[test]
    fn macro_paths_are_collected_token_by_token() {
        let tokens: Vec<TokenTree> = "crate::find_games::Thing"
            .parse::<TokenStream>()
            .expect("tokens")
            .into_iter()
            .collect();
        let Some(TokenTree::Ident(first)) = tokens.first() else {
            panic!("first token");
        };
        let (segments, consumed) = collect_macro_path(first, &tokens);
        assert_eq!(segments, segs(&["crate", "find_games", "Thing"]));
        assert_eq!(consumed, tokens.len());
        let tail: Vec<TokenTree> = "::next::last"
            .parse::<TokenStream>()
            .expect("tokens")
            .into_iter()
            .collect();
        let (segment, rest) = next_path_segment(&tail).expect("segment");
        assert_eq!(segment, "next");
        assert_eq!(rest.len(), 3);
        let bad: Vec<TokenTree> = ":next"
            .parse::<TokenStream>()
            .expect("tokens")
            .into_iter()
            .collect();
        assert!(next_path_segment(&bad).is_none());
        let punctuation: Vec<TokenTree> = "++"
            .parse::<TokenStream>()
            .expect("tokens")
            .into_iter()
            .collect();
        assert!(next_path_segment(&punctuation).is_none());
        let mixed: Vec<TokenTree> = "+:next"
            .parse::<TokenStream>()
            .expect("tokens")
            .into_iter()
            .collect();
        assert!(next_path_segment(&mixed).is_none());
    }

    #[test]
    fn use_trees_follow_self_renames_and_groups() {
        let item: syn::ItemUse =
            syn::parse_str("use crate::find_games::{self, self as f, Thing as T};")
                .expect("use tree");
        let mut visitor = visitor();
        let mut prefix = Vec::new();
        visitor.expand_use_tree(&item.tree, &mut prefix);
        assert_eq!(visitor.references.len(), 3);
        assert!(
            visitor
                .references
                .iter()
                .all(|reference| reference.target_module.as_deref() == Some("find_games"))
        );
        let empty = visitor
            .references
            .iter()
            .filter(|reference| reference.member.is_empty())
            .count();
        let thing = visitor
            .references
            .iter()
            .filter(|reference| reference.member == segs(&["Thing"]))
            .count();
        assert_eq!(empty, 2);
        assert_eq!(thing, 1);
        assert!(
            visitor
                .references
                .iter()
                .all(|reference| reference.line == 1)
        );
    }
}
