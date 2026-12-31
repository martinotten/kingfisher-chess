//! Hints for the card currently waiting for an answer.

use super::super::read_repertoire::{Edge, ExpectedMove, PositionKey, Repertoire};
use shakmaty::{Role, Square};

/// Level of the currently revealed hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintLevel {
    /// The piece or pieces that can move.
    One,
    /// The origin and destination squares.
    Two,
    /// The full expected move or moves.
    Three,
}

/// A revealed hint for the current card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hint {
    /// The piece types that have a repertoire move.
    Piece {
        /// Possible moving pieces.
        roles: Vec<Role>,
    },
    /// The origin and destination squares of the expected moves.
    Squares {
        /// Possible origin squares.
        from: Vec<Square>,
        /// Possible destination squares.
        to: Vec<Square>,
    },
    /// The expected moves themselves.
    Answer {
        /// Accepted repertoire answers.
        moves: Vec<ExpectedMove>,
    },
}

impl Hint {
    /// Level of this hint.
    pub const fn level(&self) -> HintLevel {
        match self {
            Self::Piece { .. } => HintLevel::One,
            Self::Squares { .. } => HintLevel::Two,
            Self::Answer { .. } => HintLevel::Three,
        }
    }
}

pub(super) fn build_hint(repertoire: &Repertoire, key: &PositionKey, level: u8) -> Hint {
    let edges = repertoire.edges_at(key);
    match level {
        1 => Hint::Piece {
            roles: roles_of(edges),
        },
        2 => {
            let (from, to) = squares_of(edges);
            Hint::Squares { from, to }
        }
        _ => Hint::Answer {
            moves: repertoire.expected_moves(key),
        },
    }
}

pub(super) fn roles_of(edges: &[Edge]) -> Vec<Role> {
    let mut roles = Vec::new();
    for edge in edges {
        let role = edge.chess_move.role();
        if !roles.contains(&role) {
            roles.push(role);
        }
    }
    roles
}

pub(super) fn squares_of(edges: &[Edge]) -> (Vec<Square>, Vec<Square>) {
    let mut from = Vec::new();
    for square in edges.iter().filter_map(|edge| edge.chess_move.from()) {
        push_unique(&mut from, square);
    }
    let mut to = Vec::new();
    for edge in edges {
        push_unique(&mut to, edge.chess_move.to());
    }
    (from, to)
}

fn push_unique<T: PartialEq>(items: &mut Vec<T>, value: T) {
    if !items.contains(&value) {
        items.push(value);
    }
}

#[cfg(test)]
mod tests {
    use super::push_unique;

    #[test]
    fn push_unique_keeps_one_copy_of_each_square() {
        let mut items = vec![1_u8];
        push_unique(&mut items, 1);
        push_unique(&mut items, 2);
        assert_eq!(items, vec![1, 2]);
    }
}
