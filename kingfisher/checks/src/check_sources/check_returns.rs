//! Checks that public functions use typed errors.

use std::path::Path;

use syn::visit::{self, Visit};
use syn::{
    GenericArgument, ImplItem, Item, ItemImpl, ItemMod, ItemTrait, PathArguments, ReturnType,
    Signature, TraitItem, Type, Visibility,
};

use super::read_sources::SourceFile;
use crate::report_finding::{Finding, Severity};

/// Returns findings for public functions returning `String` errors.
pub(super) fn check_returns(file: &SourceFile) -> Vec<Finding> {
    let mut collector = ReturnCollector {
        file: &file.relative,
        findings: Vec::new(),
    };
    collector.check_items(&file.syntax.items);
    collector.findings
}

struct ReturnCollector<'a> {
    file: &'a Path,
    findings: Vec<Finding>,
}

impl ReturnCollector<'_> {
    fn check_items(&mut self, items: &[Item]) {
        for item in items {
            self.check_item(item);
        }
    }

    fn check_item(&mut self, item: &Item) {
        match item {
            Item::Fn(function) => {
                self.check_signature(&function.sig, is_public(&function.vis));
            }
            Item::Type(alias) if is_public(&alias.vis) => {
                let line = alias.type_token.span.start().line;
                self.check_type(&alias.ty, line, &alias.ident.to_string());
            }
            Item::Trait(trait_item) => self.check_trait(trait_item),
            Item::Impl(impl_item) => self.check_impl(impl_item),
            Item::Mod(module) => self.check_module(module),
            _ => {}
        }
    }

    fn check_trait(&mut self, item: &ItemTrait) {
        let public = is_public(&item.vis);
        for trait_item in &item.items {
            if let TraitItem::Fn(method) = trait_item {
                self.check_signature(&method.sig, public);
            }
        }
    }

    fn check_impl(&mut self, item: &ItemImpl) {
        for impl_item in &item.items {
            if let ImplItem::Fn(method) = impl_item {
                self.check_signature(&method.sig, is_public(&method.vis));
            }
        }
    }

    fn check_module(&mut self, module: &ItemMod) {
        if let Some((_, items)) = &module.content {
            self.check_items(items);
        }
    }

    fn check_signature(&mut self, sig: &Signature, public: bool) {
        if !public {
            return;
        }
        let ReturnType::Type(_, ty) = &sig.output else {
            return;
        };
        let line = sig.fn_token.span.start().line;
        self.check_type(ty, line, &sig.ident.to_string());
    }

    fn check_type(&mut self, ty: &Type, line: usize, name: &str) {
        if type_has_string_error(ty) {
            self.findings.push(Finding {
                severity: Severity::Error,
                rule: "string-error",
                file: self.file.to_path_buf(),
                line: Some(line),
                message: format!(
                    "public item `{name}` returns a `Result` with `String` or `&str`; use a typed error instead"
                ),
            });
        }
    }
}

fn is_public(vis: &Visibility) -> bool {
    match vis {
        Visibility::Public(_) => true,
        Visibility::Restricted(restricted) => restricted.path.is_ident("crate"),
        Visibility::Inherited => false,
    }
}

fn type_has_string_error(ty: &Type) -> bool {
    let mut finder = StringResultFinder { found: false };
    finder.visit_type(ty);
    finder.found
}

struct StringResultFinder {
    found: bool,
}

impl<'ast> Visit<'ast> for StringResultFinder {
    fn visit_type(&mut self, ty: &'ast Type) {
        if self.found {
            return;
        }
        if is_string_result(ty) {
            self.found = true;
            return;
        }
        visit::visit_type(self, ty);
    }
}

fn is_string_result(ty: &Type) -> bool {
    let Type::Path(type_path) = ty else {
        return false;
    };
    if type_path.qself.is_some() {
        return false;
    }
    let Some(segment) = type_path.path.segments.last() else {
        return false;
    };
    if segment.ident != "Result" {
        return false;
    }
    let PathArguments::AngleBracketed(args) = &segment.arguments else {
        return false;
    };
    let mut type_args = args.args.iter().filter_map(|arg| match arg {
        GenericArgument::Type(inner) => Some(inner),
        _ => None,
    });
    let _ok = type_args.next();
    let Some(error) = type_args.next() else {
        return false;
    };
    is_string_or_str(error)
}

fn is_string_or_str(ty: &Type) -> bool {
    match ty {
        Type::Path(path) => {
            path.qself.is_none()
                && path
                    .path
                    .segments
                    .last()
                    .is_some_and(|segment| segment.ident == "String")
        }
        Type::Reference(reference) => is_str_type(&reference.elem),
        Type::Paren(paren) => is_string_or_str(&paren.elem),
        _ => false,
    }
}

fn is_str_type(ty: &Type) -> bool {
    match ty {
        Type::Path(path) => path.qself.is_none() && path.path.is_ident("str"),
        Type::Paren(paren) => is_str_type(&paren.elem),
        _ => false,
    }
}
