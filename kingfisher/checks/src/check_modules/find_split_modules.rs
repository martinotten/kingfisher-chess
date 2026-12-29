//! Warns when a shared module's public items fall into unrelated groups.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use proc_macro2::{TokenStream, TokenTree};
use syn::visit::Visit;

use crate::report_finding::{Finding, Severity};

use super::define_model::{Config, Workspace, find_crate};
use super::read_modules::module_items;

/// Reports shared modules whose users and public items split into components.
pub(crate) fn find_split_modules(workspace: &Workspace, config: &Config) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in &config.shared {
        if !seen.insert(entry.module.as_str()) {
            continue;
        }
        let Some((crate_short, module)) = parse_module(&entry.module) else {
            continue;
        };
        if let Some(finding) = judge_shared_module(workspace, crate_short, module) {
            findings.push(finding);
        }
    }
    findings
}

fn parse_module(module: &str) -> Option<(&str, &str)> {
    let mut parts = module.split("::");
    let crate_short = parts.next()?;
    let name = parts.next()?;
    if parts.next().is_some() || crate_short.is_empty() || name.is_empty() {
        return None;
    }
    Some((crate_short, name))
}

fn judge_shared_module(workspace: &Workspace, crate_short: &str, module: &str) -> Option<Finding> {
    let spec = find_crate(crate_short)?;
    let module_info = workspace.top_module(spec.short, module)?;
    let path = vec![module.to_owned()];
    let items = module_items(workspace, spec.short, &path)?;
    let public = collect_public_items(items);
    if public.is_empty() {
        return None;
    }
    let users = collect_user_edges(workspace, spec.short, module, &public);
    let active = active_items(&public, &users);
    let public = filter_items(&public, &active);
    let users = filter_users(&users, &active);
    let adjacency = build_adjacency(&public, &users);
    let groups = components(&adjacency);
    if groups.len() < 2 {
        return None;
    }
    let rendered: Vec<String> = groups
        .iter()
        .map(|group| format!("[{}]", group.join(", ")))
        .collect();
    Some(Finding {
        severity: Severity::Warning,
        rule: "split-module",
        file: module_info.file.clone(),
        line: Some(module_info.line),
        message: format!(
            "shared module `{}::{module}` is split into disconnected groups: {}",
            spec.short,
            rendered.join("; ")
        ),
    })
}

fn collect_public_items(items: &[syn::Item]) -> BTreeMap<String, BTreeSet<String>> {
    let names: BTreeSet<String> = items.iter().filter_map(public_item_name).collect();
    let mut mentions: BTreeMap<String, BTreeSet<String>> = names
        .iter()
        .map(|name| (name.clone(), BTreeSet::new()))
        .collect();
    for item in items {
        let owner = public_item_name(item).or_else(|| impl_owner(item));
        let Some(owner) = owner else {
            continue;
        };
        if !names.contains(&owner) {
            continue;
        }
        let found = collect_mentions(item, &names);
        add_mentions(&mut mentions, &owner, found);
    }
    mentions
}

fn add_mentions(
    mentions: &mut BTreeMap<String, BTreeSet<String>>,
    owner: &str,
    found: BTreeSet<String>,
) {
    let set = mentions.entry(owner.to_owned()).or_default();
    for name in found {
        if name != owner {
            set.insert(name);
        }
    }
}

fn public_item_name(item: &syn::Item) -> Option<String> {
    let (vis, ident) = named_item(item)?;
    if !is_public(vis) {
        return None;
    }
    Some(ident.to_string())
}

macro_rules! named_item {
    ($item:expr; $($variant:ident),+ $(,)?) => {
        match $item {
            $(syn::Item::$variant(item) => Some((&item.vis, &item.ident)),)+
            syn::Item::Fn(item) => Some((&item.vis, &item.sig.ident)),
            _ => None,
        }
    };
}

fn named_item(item: &syn::Item) -> Option<(&syn::Visibility, &syn::Ident)> {
    named_item!(
        item;
        Const,
        Enum,
        Mod,
        Static,
        Struct,
        Trait,
        TraitAlias,
        Type,
        Union,
    )
}

fn is_public(vis: &syn::Visibility) -> bool {
    !matches!(vis, syn::Visibility::Inherited)
}

fn impl_owner(item: &syn::Item) -> Option<String> {
    let syn::Item::Impl(impl_item) = item else {
        return None;
    };
    let syn::Type::Path(type_path) = impl_item.self_ty.as_ref() else {
        return None;
    };
    type_path
        .path
        .segments
        .last()
        .map(|segment| segment.ident.to_string())
}

fn collect_mentions(item: &syn::Item, names: &BTreeSet<String>) -> BTreeSet<String> {
    let mut visitor = MentionVisitor {
        names,
        found: BTreeSet::new(),
    };
    visitor.visit_item(item);
    visitor.found
}

struct MentionVisitor<'a> {
    names: &'a BTreeSet<String>,
    found: BTreeSet<String>,
}

impl MentionVisitor<'_> {
    fn note(&mut self, ident: &str) {
        if self.names.contains(ident) {
            self.found.insert(ident.to_owned());
        }
    }

    fn scan_tokens(&mut self, stream: TokenStream) {
        for token in stream {
            match token {
                TokenTree::Group(group) => self.scan_tokens(group.stream()),
                TokenTree::Ident(ident) => self.note(&ident.to_string()),
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for MentionVisitor<'_> {
    fn visit_attribute(&mut self, _attribute: &'ast syn::Attribute) {}

    fn visit_path(&mut self, path: &'ast syn::Path) {
        for segment in &path.segments {
            self.note(&segment.ident.to_string());
        }
        syn::visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.scan_tokens(mac.tokens.clone());
    }
}

fn collect_user_edges(
    workspace: &Workspace,
    crate_short: &str,
    module: &str,
    items: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut users: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for reference in &workspace.references {
        if reference.in_test {
            continue;
        }
        if reference.target_crate != crate_short {
            continue;
        }
        if reference.target_module.as_deref() != Some(module) {
            continue;
        }
        let Some(source) = reference.from_top.as_deref() else {
            continue;
        };
        if reference.from_crate == crate_short && source == module {
            continue;
        }
        let Some(item) = reference.member.first() else {
            continue;
        };
        if !items.contains_key(item) {
            continue;
        }
        let user = format!("{}::{source}", reference.from_crate);
        users.entry(user).or_default().insert(item.clone());
    }
    users
}

fn active_items(
    items: &BTreeMap<String, BTreeSet<String>>,
    users: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeSet<String> {
    let mut active: BTreeSet<String> = users.values().flatten().cloned().collect();
    let mut queue: Vec<String> = active.iter().cloned().collect();
    while let Some(name) = queue.pop() {
        let Some(mentions) = items.get(&name) else {
            continue;
        };
        for mention in mentions {
            if active.insert(mention.clone()) {
                queue.push(mention.clone());
            }
        }
    }
    active
}

fn filter_items(
    items: &BTreeMap<String, BTreeSet<String>>,
    active: &BTreeSet<String>,
) -> BTreeMap<String, BTreeSet<String>> {
    items
        .iter()
        .filter(|(name, _)| active.contains(*name))
        .map(|(name, mentions)| {
            let kept = mentions
                .iter()
                .filter(|mention| active.contains(*mention))
                .cloned()
                .collect();
            (name.clone(), kept)
        })
        .collect()
}

fn filter_users(
    users: &BTreeMap<String, BTreeSet<String>>,
    active: &BTreeSet<String>,
) -> BTreeMap<String, BTreeSet<String>> {
    users
        .iter()
        .filter_map(|(user, used)| {
            let kept: BTreeSet<String> = used
                .iter()
                .filter(|item| active.contains(*item))
                .cloned()
                .collect();
            (!kept.is_empty()).then(|| (user.clone(), kept))
        })
        .collect()
}

fn build_adjacency(
    items: &BTreeMap<String, BTreeSet<String>>,
    users: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut adjacency: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (owner, mentions) in items {
        for mention in mentions {
            add_edge(&mut adjacency, &item_key(owner), &item_key(mention));
        }
    }
    for (user, used) in users {
        for item in used {
            add_edge(&mut adjacency, &user_key(user), &item_key(item));
        }
    }
    adjacency
}

fn item_key(name: &str) -> String {
    format!("i:{name}")
}

fn user_key(name: &str) -> String {
    format!("u:{name}")
}

fn add_edge(adjacency: &mut BTreeMap<String, BTreeSet<String>>, left: &str, right: &str) {
    adjacency
        .entry(left.to_owned())
        .or_default()
        .insert(right.to_owned());
    adjacency
        .entry(right.to_owned())
        .or_default()
        .insert(left.to_owned());
}

fn components(adjacency: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    let mut visited = BTreeSet::new();
    let mut groups = Vec::new();
    for start in adjacency.keys() {
        if visited.contains(start) {
            continue;
        }
        let labels = collect_component(adjacency, start, &mut visited);
        let mut names: Vec<String> = labels.iter().map(|label| display_label(label)).collect();
        names.sort();
        groups.push(names);
    }
    groups.sort();
    groups
}

fn collect_component(
    adjacency: &BTreeMap<String, BTreeSet<String>>,
    start: &str,
    visited: &mut BTreeSet<String>,
) -> Vec<String> {
    let mut queue = VecDeque::new();
    queue.push_back(start.to_owned());
    visited.insert(start.to_owned());
    let mut labels = Vec::new();
    while let Some(node) = queue.pop_front() {
        labels.push(node.clone());
        let neighbors = adjacency.get(&node).cloned().unwrap_or_default();
        for neighbor in neighbors {
            if visited.insert(neighbor.clone()) {
                queue.push_back(neighbor);
            }
        }
    }
    labels
}

fn display_label(label: &str) -> String {
    label
        .strip_prefix("i:")
        .or_else(|| label.strip_prefix("u:"))
        .unwrap_or(label)
        .to_owned()
}

#[cfg(test)]
mod test_private {
    use std::path::PathBuf;

    use crate::check_modules::define_model::Reference;

    use super::*;

    fn segs(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    fn reference(
        ends: (
            &'static str,
            Option<&'static str>,
            &'static str,
            Option<&'static str>,
        ),
        member: &[&str],
        in_test: bool,
    ) -> Reference {
        let (from_crate, from_top, target_crate, target_module) = ends;
        Reference {
            from_crate,
            from_top: from_top.map(str::to_owned),
            file: PathBuf::from("x.rs"),
            line: 1,
            in_test,
            target_crate,
            target_module: target_module.map(str::to_owned),
            member: segs(member),
        }
    }

    #[test]
    fn parse_module_requires_two_non_empty_parts() {
        assert_eq!(parse_module("app::run_jobs"), Some(("app", "run_jobs")));
        assert_eq!(parse_module("bad"), None);
        assert_eq!(parse_module("app::a::b"), None);
        assert_eq!(parse_module("::run_jobs"), None);
        assert_eq!(parse_module("app::"), None);
    }

    #[test]
    fn public_items_and_their_mentions_are_collected() {
        let file = syn::parse_file(
            "struct Private;\nfn hidden() {}\npub const LIMIT: usize = 1;\npub enum Choice { One }\npub mod find_nested {}\npub static COUNT: usize = 0;\npub struct Job;\npub trait Runner {}\npub trait RunnerAlias = Runner;\npub type Jobs = Vec<Job>;\npub union Raw { pub value: u8 }\npub fn a() { let _ = format!(\"{}\", (b())); }\npub fn b() {}\nimpl Job { fn helper(&self) { a(); } }\n",
        )
        .expect("parse items");
        let map = collect_public_items(&file.items);
        let expected: BTreeSet<String> = [
            "LIMIT",
            "Choice",
            "find_nested",
            "COUNT",
            "Job",
            "Runner",
            "RunnerAlias",
            "Jobs",
            "Raw",
            "a",
            "b",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(map.keys().cloned().collect::<BTreeSet<_>>(), expected);
        assert_eq!(map.get("a"), Some(&BTreeSet::from(["b".to_owned()])));
        assert_eq!(map.get("Job"), Some(&BTreeSet::from(["a".to_owned()])));
        assert_eq!(map.get("b"), Some(&BTreeSet::new()));
        assert!(!map.contains_key("Private"));
        assert!(!map.contains_key("hidden"));
    }

    #[test]
    fn public_names_and_impl_owners_are_recognized() {
        let file = syn::parse_file(
            "pub struct Job;\nstruct Private;\nimpl Job {}\nimpl (Job) {}\nfn free() {}\n",
        )
        .expect("parse items");
        let mut visibilities = Vec::new();
        let mut owners = Vec::new();
        for item in &file.items {
            if let Some((vis, _)) = named_item(item) {
                visibilities.push(is_public(vis));
            }
            if let syn::Item::Impl(_) = item {
                owners.push(impl_owner(item));
            }
        }
        assert_eq!(visibilities, vec![true, false, false]);
        assert_eq!(owners, vec![Some("Job".to_owned()), None]);
        assert_eq!(public_item_name(&file.items[0]), Some("Job".to_owned()));
        assert_eq!(public_item_name(&file.items[1]), None);
        assert_eq!(public_item_name(&file.items[4]), None);
        assert_eq!(impl_owner(&file.items[4]), None);
    }

    fn edge_workspace() -> Workspace {
        Workspace {
            files: Vec::new(),
            modules: Vec::new(),
            references: vec![
                reference(
                    ("app", Some("find_games"), "app", Some("run_jobs")),
                    &["Job"],
                    false,
                ),
                reference(
                    ("ui", Some("show_settings"), "app", Some("run_jobs")),
                    &["Job"],
                    false,
                ),
                reference(
                    ("app", Some("save_game"), "app", Some("run_jobs")),
                    &["Job"],
                    true,
                ),
                reference(
                    ("app", Some("analyse_position"), "domain", Some("run_jobs")),
                    &["Job"],
                    false,
                ),
                reference(
                    ("app", Some("analyse_position"), "app", Some("other")),
                    &["Job"],
                    false,
                ),
                reference(
                    ("app", Some("run_jobs"), "app", Some("run_jobs")),
                    &["Job"],
                    false,
                ),
                reference(
                    ("app", Some("read_other"), "app", Some("run_jobs")),
                    &[],
                    false,
                ),
                reference(
                    ("app", Some("find_other"), "app", Some("run_jobs")),
                    &["Missing"],
                    false,
                ),
                reference(("app", None, "app", Some("run_jobs")), &["Job"], false),
            ],
            globs: Vec::new(),
        }
    }

    #[test]
    fn user_edges_only_come_from_real_non_test_users_of_the_shared_module() {
        let workspace = edge_workspace();
        let items = BTreeMap::from([("Job".to_owned(), BTreeSet::new())]);
        let users = collect_user_edges(&workspace, "app", "run_jobs", &items);
        let expected = BTreeMap::from([
            (
                "app::find_games".to_owned(),
                BTreeSet::from(["Job".to_owned()]),
            ),
            (
                "ui::show_settings".to_owned(),
                BTreeSet::from(["Job".to_owned()]),
            ),
        ]);
        assert_eq!(users, expected);
    }

    #[test]
    fn active_items_follow_mentions_and_filters_keep_only_active_ones() {
        let empty = BTreeSet::new();
        let set = |names: &[&str]| -> BTreeSet<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        let items = BTreeMap::from([
            ("A".to_owned(), set(&["B"])),
            ("B".to_owned(), set(&["C"])),
            ("C".to_owned(), empty.clone()),
            ("D".to_owned(), set(&["A"])),
            ("E".to_owned(), empty),
        ]);
        let users = BTreeMap::from([
            ("u1".to_owned(), set(&["A"])),
            ("u2".to_owned(), set(&["E"])),
            ("u3".to_owned(), set(&["Z"])),
        ]);
        let active = active_items(&items, &users);
        assert_eq!(active, set(&["A", "B", "C", "E", "Z"]));
        let filtered_items = filter_items(&items, &active);
        assert!(filtered_items.contains_key("C"));
        assert!(!filtered_items.contains_key("D"));
        let only_a = set(&["A"]);
        let trimmed = filter_items(&items, &only_a);
        assert_eq!(trimmed.get("A"), Some(&BTreeSet::new()));
        let active_users = filter_users(&users, &only_a);
        assert_eq!(
            active_users.keys().cloned().collect::<Vec<_>>(),
            vec!["u1".to_owned()]
        );
    }

    #[test]
    fn adjacency_components_and_labels_list_the_groups() {
        let items = BTreeMap::from([
            ("A".to_owned(), BTreeSet::from(["B".to_owned()])),
            ("B".to_owned(), BTreeSet::new()),
            ("C".to_owned(), BTreeSet::new()),
        ]);
        let users = BTreeMap::from([
            (
                "app::find_games".to_owned(),
                BTreeSet::from(["A".to_owned()]),
            ),
            (
                "ui::show_settings".to_owned(),
                BTreeSet::from(["C".to_owned()]),
            ),
        ]);
        let adjacency = build_adjacency(&items, &users);
        assert_eq!(
            adjacency.get(&item_key("A")),
            Some(&BTreeSet::from([
                item_key("B"),
                user_key("app::find_games")
            ]))
        );
        let groups = components(&adjacency);
        let group = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        assert_eq!(
            groups,
            vec![
                group(&["A", "B", "app::find_games"]),
                group(&["C", "ui::show_settings"]),
            ]
        );
        assert_eq!(item_key("Thing"), "i:Thing");
        assert_eq!(user_key("app::find_games"), "u:app::find_games");
        assert_eq!(display_label("i:Thing"), "Thing");
        assert_eq!(display_label("u:app::find_games"), "app::find_games");
    }
}
