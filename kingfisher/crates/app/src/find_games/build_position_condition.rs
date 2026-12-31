//! Converts a board position into an exact or contained-position condition.

use shakmaty::{Board, Chess, Position, Square};

use crate::filter_games::{BoardCondition, PieceOnSquare, PiecesCondition};

/// How a searched position must match a game position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PositionMatch {
    /// Board, side to move, castling and en passant must be equal.
    #[default]
    Exact,
    /// The pieces of the position must all appear on their squares.
    Contained,
}

impl PositionMatch {
    /// Builds the board condition for `position`.
    pub fn condition(self, position: &Chess) -> BoardCondition {
        match self {
            Self::Exact => BoardCondition::Exact(position.clone()),
            Self::Contained => BoardCondition::Pieces(contained(position.board())),
        }
    }
}

fn contained(board: &Board) -> PiecesCondition {
    let occupied = Square::ALL
        .into_iter()
        .filter_map(|square| {
            board.piece_at(square).map(|piece| PieceOnSquare {
                square,
                piece: Some(piece),
            })
        })
        .collect();
    PiecesCondition {
        occupied,
        empty: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_contained_conditions_differ_in_constraints() {
        let position = Chess::new();
        assert_eq!(
            PositionMatch::Exact.condition(&position),
            BoardCondition::Exact(position.clone())
        );
        let BoardCondition::Pieces(pieces) = PositionMatch::Contained.condition(&position) else {
            panic!("expected pieces condition");
        };
        assert_eq!(pieces.occupied.len(), 32);
        assert!(pieces.empty.is_empty());
        assert!(pieces.occupied[0].piece.is_some());
    }
}
