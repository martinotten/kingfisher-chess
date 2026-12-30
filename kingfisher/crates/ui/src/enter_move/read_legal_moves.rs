//! Helpers for inspecting legal shakmaty moves.

use shakmaty::{Move, Role, Square};

/// The origin square of a move.
pub(crate) fn move_from(moves: Move) -> Option<Square> {
    moves.from()
}

/// The final king square of a castling move.
pub(crate) fn castle_king_destination(moves: Move) -> Option<Square> {
    let Move::Castle { king, rook } = moves else {
        return None;
    };
    let raw_king = u8::from(king);
    let raw_rook = u8::from(rook);
    let rank = raw_king / 8;
    let file = if raw_rook % 8 > raw_king % 8 { 6 } else { 2 };
    Square::try_from(rank * 8 + file).ok()
}

/// Whether a legal move goes from `from` to `to`, including both castling gestures.
pub(crate) fn matches_squares(moves: Move, from: Square, to: Square) -> bool {
    if moves.from() != Some(from) {
        return false;
    }
    moves.to() == to || castle_king_destination(moves) == Some(to)
}

/// The promotion roles available among moves, ordered queen first.
pub(crate) fn promotion_roles(moves: &[Move]) -> Vec<Role> {
    [Role::Queen, Role::Rook, Role::Bishop, Role::Knight]
        .into_iter()
        .filter(|role| {
            moves.iter().any(|moves| {
                matches!(*moves, Move::Normal { promotion: Some(chosen), .. } if chosen == *role)
            })
        })
        .collect()
}
