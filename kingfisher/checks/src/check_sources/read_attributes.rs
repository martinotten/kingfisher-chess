//! Shared inspection of attribute syntax.

use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, Lit, Meta, Path, Token};

/// Whether an attribute is `#[cfg(test)]`.
pub(super) fn is_cfg_test(attr: &Attribute) -> bool {
    attr.path().is_ident("cfg")
        && attr
            .meta
            .require_list()
            .is_ok_and(|list| list.tokens.to_string().trim() == "test")
}

/// Returns the path of any meta item.
pub(super) fn meta_path(meta: &Meta) -> &Path {
    match meta {
        Meta::Path(path)
        | Meta::List(syn::MetaList { path, .. })
        | Meta::NameValue(syn::MetaNameValue { path, .. }) => path,
    }
}

/// Whether the meta item names an `allow` or `expect` lint attribute.
pub(super) fn is_lint_suppression(path: &Path) -> bool {
    path.is_ident("allow") || path.is_ident("expect")
}

/// Whether the meta item is a `cfg_attr`.
pub(super) fn is_cfg_attr(path: &Path) -> bool {
    path.is_ident("cfg_attr")
}

/// Whether the path is exactly `mutants::skip`.
pub(super) fn is_mutants_skip(path: &Path) -> bool {
    let mut segments = path.segments.iter();
    let first = segments.next();
    let second = segments.next();
    matches!(
        (first, second, segments.next()),
        (Some(a), Some(b), None) if a.ident == "mutants" && b.ident == "skip"
    )
}

/// Whether a lint attribute carries a `reason` string of at least ten characters.
pub(super) fn has_reason(meta: &Meta) -> bool {
    let Meta::List(list) = meta else {
        return false;
    };
    let Ok(items) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) else {
        return false;
    };
    items.iter().any(has_long_reason)
}

fn has_long_reason(meta: &Meta) -> bool {
    let Meta::NameValue(name_value) = meta else {
        return false;
    };
    if !name_value.path.is_ident("reason") {
        return false;
    }
    let Expr::Lit(expr) = &name_value.value else {
        return false;
    };
    let Lit::Str(text) = &expr.lit else {
        return false;
    };
    text.value().chars().count() >= 10
}
