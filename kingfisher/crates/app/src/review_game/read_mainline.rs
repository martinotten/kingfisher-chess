//! Reads the main line of a game snapshot into positions and search targets.

use kingfisher_domain::game_tree::{GameTree, NodeId, Step};
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Color, Move, Position};

use crate::run_engine::{MultiPv, SearchLimit, SearchRequest};

/// The main line of a tree snapshot with everything a review needs.
#[derive(Clone, Debug)]
pub(super) struct MainlineData {
    pub(super) nodes: Vec<NodeId>,
    pub(super) positions: Vec<Chess>,
    pub(super) steps: Vec<Step>,
    pub(super) sans: Vec<String>,
    pub(super) start: Chess,
    pub(super) targets: Vec<usize>,
    pub(super) total: usize,
}

impl MainlineData {
    /// Reads the main line; `None` only for an inconsistent tree.
    pub(super) fn read(tree: &GameTree) -> Option<Self> {
        let nodes: Vec<NodeId> = tree.main_line().collect();
        let root_node = tree.node(*nodes.first()?)?;
        let mut positions = vec![root_node.position().clone()];
        let mut steps = Vec::new();
        let mut sans = Vec::new();
        for id in nodes.iter().skip(1) {
            let node = tree.node(*id)?;
            let step = node.step()?;
            let before = positions.last()?;
            sans.push(describe_step(before, step));
            steps.push(step);
            positions.push(node.position().clone());
        }
        let targets = if steps.is_empty() {
            Vec::new()
        } else {
            positions
                .iter()
                .enumerate()
                .filter(|(_, position)| !is_terminal(position))
                .map(|(index, _)| index)
                .collect()
        };
        let total = targets.len();
        Some(Self {
            nodes,
            positions,
            steps,
            sans,
            start: tree.start().position().clone(),
            targets,
            total,
        })
    }

    /// Number of played main-line moves.
    pub(super) fn move_count(&self) -> usize {
        self.steps.len()
    }

    /// The side that played move `index`.
    pub(super) fn mover(&self, index: usize) -> Option<Color> {
        Some(self.positions.get(index)?.turn())
    }

    /// Builds the engine request for the position after `index` moves.
    pub(super) fn search_request(
        &self,
        index: usize,
        limit: SearchLimit,
        multipv: MultiPv,
    ) -> Option<SearchRequest> {
        let (start, moves) = self.search_path(index)?;
        Some(SearchRequest {
            position: start,
            moves,
            searchmoves: Vec::new(),
            multipv,
            limit,
        })
    }

    fn search_path(&self, index: usize) -> Option<(Chess, Vec<Move>)> {
        if index == 0 {
            return Some((self.start.clone(), Vec::new()));
        }
        let mut moves = Vec::with_capacity(index);
        for step in self.steps.get(..index)? {
            match step {
                Step::Move(mv) => moves.push(*mv),
                // A null move is not a legal UCI move; search the resulting
                // position on its own instead of a broken move history.
                Step::Null => return Some((self.positions.get(index)?.clone(), Vec::new())),
            }
        }
        Some((self.start.clone(), moves))
    }
}

/// Whether a position ends the game by mate or stalemate.
pub(super) fn is_terminal(position: &Chess) -> bool {
    position.is_checkmate() || position.is_stalemate()
}

/// SAN of a step in the position before it.
pub(super) fn describe_step(position: &Chess, step: Step) -> String {
    match step {
        Step::Move(mv) => SanPlus::from_move(position.clone(), mv).to_string(),
        Step::Null => "null".to_owned(),
    }
}
