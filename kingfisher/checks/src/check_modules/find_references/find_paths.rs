//! Helpers that resolve and scan paths and test attributes.

use proc_macro2::{Delimiter, TokenStream, TokenTree};

use super::super::read_modules::crate_short_from_lib;

pub(super) fn is_cfg_test_attribute(attr: &syn::Attribute) -> bool {
    if !attr.path().is_ident("cfg") {
        return false;
    }
    let syn::Meta::List(list) = &attr.meta else {
        return false;
    };
    cfg_predicate_is_test(list.tokens.clone())
}

pub(super) fn cfg_predicate_is_test(stream: TokenStream) -> bool {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    match tokens.as_slice() {
        [TokenTree::Ident(ident)] => ident == "test",
        [TokenTree::Ident(ident), TokenTree::Group(group)]
            if ident == "all" && group.delimiter() == Delimiter::Parenthesis =>
        {
            cfg_all_has_plain_test(group.stream())
        }
        _ => false,
    }
}

pub(super) fn cfg_all_has_plain_test(stream: TokenStream) -> bool {
    let mut current = Vec::new();
    for token in stream {
        match &token {
            TokenTree::Punct(punct) if punct.as_char() == ',' => {
                if is_plain_test(&current) {
                    return true;
                }
                current.clear();
            }
            _ => current.push(token),
        }
    }
    is_plain_test(&current)
}

pub(super) fn is_plain_test(tokens: &[TokenTree]) -> bool {
    matches!(tokens, [TokenTree::Ident(ident)] if ident == "test")
}

pub(super) fn literal_path_segments(literal: &proc_macro2::Literal) -> Option<Vec<String>> {
    let value: syn::LitStr = syn::parse_str(&literal.to_string()).ok()?;
    path_segments_from_text(&value.value())
}

pub(super) fn path_segments_from_text(text: &str) -> Option<Vec<String>> {
    let prefix_ok = text.starts_with("crate::")
        || text.starts_with("super::")
        || text.starts_with("self::")
        || text.starts_with("kingfisher_");
    if !prefix_ok {
        return None;
    }
    let mut segments = Vec::new();
    for part in text.split("::") {
        if part.is_empty()
            || !part
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            return None;
        }
        segments.push(part.to_owned());
    }
    Some(segments)
}

pub(super) fn is_root_name(name: &str) -> bool {
    matches!(name, "crate" | "super" | "self") || name.starts_with("kingfisher_")
}

pub(super) fn collect_macro_path(
    first: &proc_macro2::Ident,
    tokens: &[TokenTree],
) -> (Vec<String>, usize) {
    let mut segments = vec![first.to_string()];
    let mut consumed = 1usize;
    let mut rest = tokens.get(1..).unwrap_or(&[]);
    while let Some((segment, next)) = next_path_segment(rest) {
        segments.push(segment);
        consumed = consumed.saturating_add(3);
        if next.is_empty() {
            break;
        }
        rest = next;
    }
    (segments, consumed)
}

pub(super) fn next_path_segment(tokens: &[TokenTree]) -> Option<(String, &[TokenTree])> {
    let [
        TokenTree::Punct(first),
        TokenTree::Punct(second),
        TokenTree::Ident(ident),
        ..,
    ] = tokens
    else {
        return None;
    };
    if first.as_char() != ':' || second.as_char() != ':' {
        return None;
    }
    Some((ident.to_string(), tokens.get(3..)?))
}

pub(super) enum Resolved {
    Local(Vec<String>), // pub(super) enum variants are visible
    External(&'static str, Vec<String>),
}

pub(super) fn resolve_segments(
    from_crate: &'static str,
    from_path: &[String],
    segments: &[String],
) -> Option<Resolved> {
    let first = segments.first()?;
    match first.as_str() {
        "crate" => {
            let rest = segments.iter().skip(1).cloned().collect();
            Some(Resolved::Local(rest))
        }
        "self" => {
            let mut path = from_path.to_vec();
            path.extend(segments.iter().skip(1).cloned());
            Some(Resolved::Local(path))
        }
        "super" => Some(Resolved::Local(resolve_super(from_path, segments))),
        _ => {
            let short = crate_short_from_lib(first)?;
            let rest = segments.iter().skip(1).cloned().collect();
            if short == from_crate {
                Some(Resolved::Local(rest))
            } else {
                Some(Resolved::External(short, rest))
            }
        }
    }
}

pub(super) fn resolve_super(from_path: &[String], segments: &[String]) -> Vec<String> {
    let super_count = segments
        .iter()
        .take_while(|segment| segment.as_str() == "super")
        .count();
    let mut path = from_path.to_vec();
    path.truncate(path.len().saturating_sub(super_count));
    path.extend(segments.iter().skip(super_count).cloned());
    path
}
