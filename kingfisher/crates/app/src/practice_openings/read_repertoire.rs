//! Builds the position graph, cards and transposition handling from a PGN.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use kingfisher_domain::game_tree::{GameTree, Step};
use kingfisher_domain::parse_pgn::parse_pgn;
use serde::{Deserialize, Serialize};
use shakmaty::fen::Fen;
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Color, EnPassantMode, Move, Position};

/// A position identity that ignores move clocks and keeps castling and en passant.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PositionKey(String);

impl PositionKey {
    /// Canonical key of a position.
    pub fn of(position: &Chess) -> Self {
        let fen = Fen::from_position(position, EnPassantMode::Legal).to_string();
        let key = fen
            .split_whitespace()
            .take(4)
            .collect::<Vec<_>>()
            .join(" ");
        Self(key)
    }

    /// The canonical FEN-like key text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PositionKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// One move expected from a card position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpectedMove {
    /// The move in shakmaty form.
    pub chess_move: Move,
    /// SAN of the move in the card position.
    pub san: String,
}

/// A position where the trainee has to move, with all repertoire answers.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// Canonical identity of the position.
    pub key: PositionKey,
    /// The board before the expected move.
    pub position: Chess,
    /// Accepted answers; a correct alternative of the repertoire counts.
    pub expected: Vec<ExpectedMove>,
}

#[derive(Clone, Debug)]
pub(super) struct Edge {
    pub(super) chess_move: Move,
    pub(super) san: String,
    pub(super) child: PositionKey,
}

#[derive(Clone, Debug)]
pub(super) struct GraphNode {
    pub(super) position: Chess,
    pub(super) edges: Vec<Edge>,
}

struct GameEdge {
    parent: PositionKey,
    child: PositionKey,
    child_position: Chess,
    chess_move: Move,
    san: String,
}

/// A repertoire parsed from a PGN file for one trained colour.
#[derive(Clone, Debug)]
pub struct Repertoire {
    color: Color,
    nodes: BTreeMap<PositionKey, GraphNode>,
    roots: Vec<PositionKey>,
    cards: Vec<Card>,
    card_index: BTreeMap<PositionKey, usize>,
}

impl Repertoire {
    /// Parses every game in `pgn` into one transposition-aware repertoire.
    pub fn from_pgn(pgn: &str, color: Color) -> Self {
        let mut repertoire = Self {
            color,
            nodes: BTreeMap::new(),
            roots: Vec::new(),
            cards: Vec::new(),
            card_index: BTreeMap::new(),
        };
        for parsed in parse_pgn(pgn) {
            repertoire.add_game(&parsed.tree);
        }
        repertoire.build_cards();
        repertoire
    }

    /// The colour being trained.
    pub const fn color(&self) -> Color {
        self.color
    }

    /// Cards in deterministic breadth-first order from the repertoire roots.
    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    /// Looks up one card by position key.
    pub fn card(&self, key: &PositionKey) -> Option<&Card> {
        self.card_index
            .get(key)
            .and_then(|index| self.cards.get(*index))
    }

    /// The position of a known graph node.
    pub fn position(&self, key: &PositionKey) -> Option<&Chess> {
        self.nodes.get(key).map(|node| &node.position)
    }

    /// All repertoire moves from a card position.
    pub fn expected_moves(&self, key: &PositionKey) -> Vec<ExpectedMove> {
        self.edges_at(key)
            .iter()
            .map(|edge| ExpectedMove {
                chess_move: edge.chess_move,
                san: edge.san.clone(),
            })
            .collect()
    }

    pub(super) fn edges_at(&self, key: &PositionKey) -> &[Edge] {
        self.nodes
            .get(key)
            .map_or(&[] as &[Edge], |node| node.edges.as_slice())
    }

    pub(super) fn roots(&self) -> &[PositionKey] {
        &self.roots
    }

    pub(super) fn line_san(&self, target: &PositionKey) -> Vec<String> {
        let mut previous: BTreeMap<PositionKey, (PositionKey, String)> = BTreeMap::new();
        let mut queue: VecDeque<PositionKey> = VecDeque::new();
        let mut seen: BTreeSet<PositionKey> = BTreeSet::new();
        for root in &self.roots {
            seen.insert(root.clone());
            queue.push_back(root.clone());
        }
        while let Some(key) = queue.pop_front() {
            if &key == target {
                break;
            }
            for edge in self.edges_at(&key) {
                if seen.insert(edge.child.clone()) {
                    previous.insert(edge.child.clone(), (key.clone(), edge.san.clone()));
                    queue.push_back(edge.child.clone());
                }
            }
        }
        let mut line = Vec::new();
        let mut current = target.clone();
        while let Some((parent, san)) = previous.get(&current) {
            line.push(san.clone());
            current = parent.clone();
        }
        line.reverse();
        line
    }

    fn add_game(&mut self, tree: &GameTree) {
        let root_position = tree.start().position().clone();
        let root_key = ensure_node(&mut self.nodes, &root_position);
        if !self.roots.contains(&root_key) {
            self.roots.push(root_key.clone());
        }
        let edges = collect_edges(tree, root_key);
        for edge in edges {
            ensure_node(&mut self.nodes, &edge.child_position);
            if let Some(node) = self.nodes.get_mut(&edge.parent)
                && !node
                    .edges
                    .iter()
                    .any(|existing| existing.chess_move == edge.chess_move)
            {
                node.edges.push(Edge {
                    chess_move: edge.chess_move,
                    san: edge.san,
                    child: edge.child,
                });
            }
        }
    }

    fn build_cards(&mut self) {
        let mut seen: BTreeSet<PositionKey> = BTreeSet::new();
        let mut queue: VecDeque<PositionKey> = self.roots.iter().cloned().collect();
        while let Some(key) = queue.pop_front() {
            if !seen.insert(key.clone()) {
                continue;
            }
            let Some(node) = self.nodes.get(&key) else {
                continue;
            };
            if node.position.turn() == self.color && !node.edges.is_empty() {
                let card = Card {
                    key: key.clone(),
                    position: node.position.clone(),
                    expected: node
                        .edges
                        .iter()
                        .map(|edge| ExpectedMove {
                            chess_move: edge.chess_move,
                            san: edge.san.clone(),
                        })
                        .collect(),
                };
                self.card_index.insert(key, self.cards.len());
                self.cards.push(card);
            }
            for edge in &node.edges {
                queue.push_back(edge.child.clone());
            }
        }
    }
}

fn ensure_node(nodes: &mut BTreeMap<PositionKey, GraphNode>, position: &Chess) -> PositionKey {
    let key = PositionKey::of(position);
    nodes.entry(key.clone()).or_insert_with(|| GraphNode {
        position: position.clone(),
        edges: Vec::new(),
    });
    key
}

fn collect_edges(tree: &GameTree, root_key: PositionKey) -> Vec<GameEdge> {
    let mut edges = Vec::new();
    let Some(descendants) = tree.descendants(tree.root()) else {
        return edges;
    };
    for id in descendants {
        let Some(node) = tree.node(id) else {
            continue;
        };
        let Some(parent_id) = node.parent() else {
            continue;
        };
        let Some(parent) = tree.node(parent_id) else {
            continue;
        };
        let Some(Step::Move(chess_move)) = node.step() else {
            continue;
        };
        let san = SanPlus::from_move(parent.position().clone(), chess_move).to_string();
        edges.push(GameEdge {
            parent: if parent_id == tree.root() {
                root_key.clone()
            } else {
                PositionKey::of(parent.position())
            },
            child: PositionKey::of(node.position()),
            child_position: node.position().clone(),
            chess_move,
            san,
        });
    }
    edges
}

#[cfg(test)]
pub(super) fn synthetic_cards(count: usize) -> Repertoire {
    let position = Chess::default();
    let root_key = PositionKey::of(&position);
    let mut repertoire = Repertoire {
        color: Color::White,
        nodes: BTreeMap::new(),
        roots: vec![root_key.clone()],
        cards: Vec::with_capacity(count),
        card_index: BTreeMap::new(),
    };
    repertoire.nodes.insert(
        root_key.clone(),
        GraphNode {
            position: position.clone(),
            edges: Vec::new(),
        },
    );
    for index in 0..count {
        let key = PositionKey(format!("synthetic-{index}"));
        let edge = Edge {
            chess_move: Move::Normal {
                role: shakmaty::Role::Pawn,
                from: shakmaty::Square::A2,
                capture: None,
                to: shakmaty::Square::A3,
                promotion: None,
            },
            san: "a3".into(),
            child: root_key.clone(),
        };
        repertoire.nodes.insert(
            key.clone(),
            GraphNode {
                position: position.clone(),
                edges: vec![edge],
            },
        );
        repertoire
            .card_index
            .insert(key.clone(), repertoire.cards.len());
        repertoire.cards.push(Card {
            key,
            position: position.clone(),
            expected: vec![ExpectedMove {
                chess_move: Move::Normal {
                    role: shakmaty::Role::Pawn,
                    from: shakmaty::Square::A2,
                    capture: None,
                    to: shakmaty::Square::A3,
                    promotion: None,
                },
                san: "a3".into(),
            }],
        });
    }
    repertoire
}
