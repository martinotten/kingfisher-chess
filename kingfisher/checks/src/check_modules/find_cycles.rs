//! Finds cycles between top-level modules of the same crate.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::report_finding::{Finding, Severity};

use super::define_model::{CRATES, Workspace};

type EdgeLocation = (PathBuf, usize);
type EdgeMap = BTreeMap<(String, String), EdgeLocation>;
type Adjacency = BTreeMap<String, Vec<String>>;

struct ModuleGraph {
    edges: EdgeMap,
    adjacency: Adjacency,
    nodes: BTreeSet<String>,
}

/// Reports every module cycle in the checked crates.
pub(crate) fn find_cycles(workspace: &Workspace) -> Vec<Finding> {
    let mut findings = Vec::new();
    for spec in CRATES.iter().filter(|spec| spec.check_imports) {
        let graph = build_graph(workspace, spec.short);
        let mut search = CycleSearch {
            adjacency: graph.adjacency,
            edges: graph.edges,
            colors: BTreeMap::new(),
            stack: Vec::new(),
            cycles: BTreeMap::new(),
        };
        for node in graph.nodes {
            if search.colors.get(&node).copied().unwrap_or(0) == 0 {
                search.visit(&node);
            }
        }
        findings.extend(cycle_findings(spec.short, &search.cycles));
    }
    findings
}

fn build_graph(workspace: &Workspace, crate_short: &'static str) -> ModuleGraph {
    let mut adjacency: Adjacency = BTreeMap::new();
    let mut edges: EdgeMap = BTreeMap::new();
    let mut nodes = BTreeSet::new();
    for reference in &workspace.references {
        if reference.from_crate != crate_short {
            continue;
        }
        if reference.target_crate != crate_short {
            continue;
        }
        let (Some(source), Some(target)) = (
            reference.from_top.as_deref(),
            reference.target_module.as_deref(),
        ) else {
            continue;
        };
        if source == target {
            continue;
        }
        if !workspace.has_top_module(crate_short, source) {
            continue;
        }
        if !workspace.has_top_module(crate_short, target) {
            continue;
        }
        nodes.insert(source.to_owned());
        nodes.insert(target.to_owned());
        add_edge(&mut adjacency, &mut edges, (source, target), reference);
    }
    for targets in adjacency.values_mut() {
        targets.sort();
        targets.dedup();
    }
    ModuleGraph {
        edges,
        adjacency,
        nodes,
    }
}

fn add_edge(
    adjacency: &mut Adjacency,
    edges: &mut EdgeMap,
    pair: (&str, &str),
    reference: &super::define_model::Reference,
) {
    let (source, target) = pair;
    let key = (source.to_owned(), target.to_owned());
    edges
        .entry(key)
        .or_insert_with(|| (reference.file.clone(), reference.line));
    adjacency
        .entry(source.to_owned())
        .or_default()
        .push(target.to_owned());
}

struct CycleSearch {
    adjacency: Adjacency,
    edges: EdgeMap,
    colors: BTreeMap<String, u8>,
    stack: Vec<String>,
    cycles: BTreeMap<Vec<String>, EdgeLocation>,
}

impl CycleSearch {
    fn visit(&mut self, node: &str) {
        self.colors.insert(node.to_owned(), 1);
        self.stack.push(node.to_owned());
        let neighbors = self.adjacency.get(node).cloned().unwrap_or_default();
        for neighbor in neighbors {
            self.visit_neighbor(node, &neighbor);
        }
        self.stack.pop();
        self.colors.insert(node.to_owned(), 2);
    }

    fn visit_neighbor(&mut self, node: &str, neighbor: &str) {
        let color = self.colors.get(neighbor).copied().unwrap_or(0);
        if color == 0 {
            self.visit(neighbor);
        } else if color == 1 {
            self.record_cycle(node, neighbor);
        }
    }

    fn record_cycle(&mut self, current: &str, target: &str) {
        let position = self
            .stack
            .iter()
            .position(|name| name == target)
            .unwrap_or_default();
        let cycle: Vec<String> = self.stack.iter().skip(position).cloned().collect();
        let canonical = rotate_to_smallest(&cycle);
        let location = self
            .edges
            .get(&(current.to_owned(), target.to_owned()))
            .cloned()
            .unwrap_or_default();
        self.cycles.entry(canonical).or_insert(location);
    }
}

fn rotate_to_smallest(cycle: &[String]) -> Vec<String> {
    let position = cycle
        .iter()
        .enumerate()
        .min_by(|left, right| left.1.cmp(right.1))
        .map(|(index, _)| index)
        .unwrap_or(0);
    let mut rotated = Vec::with_capacity(cycle.len());
    rotated.extend(cycle.iter().skip(position).cloned());
    rotated.extend(cycle.iter().take(position).cloned());
    rotated
}

fn cycle_findings(crate_short: &str, cycles: &BTreeMap<Vec<String>, EdgeLocation>) -> Vec<Finding> {
    cycles
        .iter()
        .map(|(cycle, (file, line))| {
            let mut names: Vec<String> = cycle
                .iter()
                .map(|module| format!("{crate_short}::{module}"))
                .collect();
            if let Some(first) = cycle.first() {
                names.push(format!("{crate_short}::{first}"));
            }
            Finding {
                severity: Severity::Error,
                rule: "module-cycle",
                file: file.clone(),
                line: Some(*line),
                message: format!("module cycle: {}", names.join(" -> ")),
            }
        })
        .collect()
}

#[cfg(test)]
mod test_private {
    use super::*;

    fn segs(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    fn module(crate_short: &'static str, path: &[&str]) -> super::super::define_model::ModuleInfo {
        super::super::define_model::ModuleInfo {
            crate_short,
            path: segs(path),
            file: PathBuf::from("x.rs"),
            line: 1,
        }
    }

    fn reference(
        ends: (
            &'static str,
            Option<&'static str>,
            &'static str,
            Option<&'static str>,
        ),
        member: &[&str],
    ) -> super::super::define_model::Reference {
        let (from_crate, from_top, target_crate, target_module) = ends;
        super::super::define_model::Reference {
            from_crate,
            from_top: from_top.map(str::to_owned),
            file: PathBuf::from("x.rs"),
            line: 3,
            in_test: false,
            target_crate,
            target_module: target_module.map(str::to_owned),
            member: segs(member),
        }
    }

    fn graph_workspace() -> Workspace {
        Workspace {
            files: Vec::new(),
            modules: vec![
                module("app", &["find_games"]),
                module("app", &["save_game"]),
                module("app", &["find_games", "nested"]),
                module("domain", &["find_games"]),
            ],
            references: vec![
                reference(
                    ("app", Some("find_games"), "app", Some("save_game")),
                    &["Thing"],
                ),
                reference(
                    ("domain", Some("save_game"), "app", Some("find_games")),
                    &["Thing"],
                ),
                reference(
                    ("app", Some("save_game"), "domain", Some("find_games")),
                    &["Thing"],
                ),
                reference(
                    ("app", Some("find_games"), "app", Some("find_games")),
                    &["Thing"],
                ),
                reference(
                    ("app", Some("find_games"), "app", Some("missing")),
                    &["Thing"],
                ),
                reference(
                    ("app", Some("nested"), "app", Some("save_game")),
                    &["Thing"],
                ),
                reference(("app", None, "app", Some("save_game")), &["Thing"]),
                reference(
                    ("app", Some("find_games"), "app", Some("save_game")),
                    &["Again"],
                ),
            ],
            globs: Vec::new(),
        }
    }

    #[test]
    fn build_graph_keeps_only_same_crate_edges_between_existing_modules() {
        let workspace = graph_workspace();
        let graph = build_graph(&workspace, "app");
        assert_eq!(
            graph.nodes,
            BTreeSet::from(["find_games".to_owned(), "save_game".to_owned()])
        );
        assert_eq!(
            graph.adjacency.get("find_games"),
            Some(&vec!["save_game".to_owned()])
        );
        assert!(!graph.adjacency.contains_key("save_game"));
        assert_eq!(graph.edges.len(), 1);
        let location = graph
            .edges
            .get(&("find_games".to_owned(), "save_game".to_owned()))
            .expect("edge location");
        assert_eq!(location.0, PathBuf::from("x.rs"));
        assert_eq!(location.1, 3);
        let domain = build_graph(&workspace, "domain");
        assert!(domain.nodes.is_empty());
    }

    #[test]
    fn rotate_to_smallest_rotates_the_lexicographically_first_module_to_front() {
        assert_eq!(
            rotate_to_smallest(&segs(&["save_game", "find_games", "analyse_position"])),
            segs(&["analyse_position", "save_game", "find_games"])
        );
        assert_eq!(
            rotate_to_smallest(&segs(&["find_games"])),
            segs(&["find_games"])
        );
    }

    #[test]
    fn a_finished_neighbour_does_not_close_a_cycle() {
        let edges: EdgeMap = BTreeMap::from([
            (
                ("find_games".to_owned(), "save_game".to_owned()),
                (PathBuf::from("x.rs"), 1),
            ),
            (
                ("find_games".to_owned(), "analyse_position".to_owned()),
                (PathBuf::from("x.rs"), 2),
            ),
            (
                ("save_game".to_owned(), "analyse_position".to_owned()),
                (PathBuf::from("x.rs"), 3),
            ),
        ]);
        let adjacency: Adjacency = BTreeMap::from([
            (
                "find_games".to_owned(),
                vec!["analyse_position".to_owned(), "save_game".to_owned()],
            ),
            ("save_game".to_owned(), vec!["analyse_position".to_owned()]),
        ]);
        let mut search = CycleSearch {
            adjacency,
            edges,
            colors: BTreeMap::new(),
            stack: Vec::new(),
            cycles: BTreeMap::new(),
        };
        search.visit("find_games");
        search.visit("save_game");
        search.visit("analyse_position");
        assert!(search.cycles.is_empty());
    }
}
