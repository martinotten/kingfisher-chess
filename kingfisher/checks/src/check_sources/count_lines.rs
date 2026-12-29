//! Counts compiled lines, ignoring items guarded by `#[cfg(test)]`.

use std::collections::HashSet;

use proc_macro2::Span;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, ImplItem, Item, TraitItem};

use super::read_attributes::is_cfg_test;
use super::read_sources::SourceFile;
use crate::report_finding::{Finding, Severity};

const MAX_LINES: usize = 400;

/// Returns a finding when the file has too many lines outside tests.
pub(super) fn check_file_length(file: &SourceFile) -> Option<Finding> {
    let counted = count_lines(&file.syntax, &file.source);
    (counted > MAX_LINES).then(|| Finding {
        severity: Severity::Error,
        rule: "file-length",
        file: file.relative.clone(),
        line: Some(1),
        message: format!("file has {counted} lines outside tests, at most {MAX_LINES} are allowed"),
    })
}

fn count_lines(syntax: &syn::File, source: &str) -> usize {
    let total = source.lines().count();
    let mut collector = ExcludedLines {
        lines: HashSet::new(),
    };
    collector.visit_file(syntax);
    total.saturating_sub(collector.lines.len())
}

struct ExcludedLines {
    lines: HashSet<usize>,
}

impl ExcludedLines {
    fn add(&mut self, attrs: &[Attribute], span: Span) {
        if attrs.iter().any(is_cfg_test) {
            self.lines.extend(item_line_range(attrs, span));
        }
    }
}

impl<'ast> Visit<'ast> for ExcludedLines {
    fn visit_item(&mut self, item: &'ast Item) {
        self.add(item_attrs(item), item.span());
        visit::visit_item(self, item);
    }

    fn visit_impl_item(&mut self, item: &'ast ImplItem) {
        self.add(impl_item_attrs(item), item.span());
        visit::visit_impl_item(self, item);
    }

    fn visit_trait_item(&mut self, item: &'ast TraitItem) {
        self.add(trait_item_attrs(item), item.span());
        visit::visit_trait_item(self, item);
    }
}

fn item_line_range(attrs: &[Attribute], span: Span) -> std::ops::RangeInclusive<usize> {
    let start = attrs
        .iter()
        .find(|attr| is_cfg_test(attr))
        .map(|attr| attr.span().start().line)
        .unwrap_or(span.start().line);
    start..=span.end().line
}

fn item_attrs(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::ExternCrate(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::ForeignMod(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::TraitAlias(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

fn impl_item_attrs(item: &ImplItem) -> &[Attribute] {
    match item {
        ImplItem::Const(item) => &item.attrs,
        ImplItem::Fn(item) => &item.attrs,
        ImplItem::Type(item) => &item.attrs,
        ImplItem::Macro(item) => &item.attrs,
        _ => &[],
    }
}

fn trait_item_attrs(item: &TraitItem) -> &[Attribute] {
    match item {
        TraitItem::Const(item) => &item.attrs,
        TraitItem::Fn(item) => &item.attrs,
        TraitItem::Type(item) => &item.attrs,
        TraitItem::Macro(item) => &item.attrs,
        _ => &[],
    }
}
