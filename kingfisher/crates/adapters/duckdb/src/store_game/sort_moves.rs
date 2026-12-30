//! Stable move numbering independent of shakmaty's move generation order.

use shakmaty::{Chess, Move, Position, Square};

use super::describe_game::NO_MOVE_BYTE;
use super::error::StoreError;

/// Position of a move in the defined `(from, to, promotion)` order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct MoveKey {
    from: u32,
    to: u32,
    promotion: u8,
}

fn move_key(chess_move: Move) -> MoveKey {
    MoveKey {
        from: chess_move.from().map_or(u32::MAX, Square::to_u32),
        to: chess_move.to().to_u32(),
        promotion: chess_move.promotion().map_or(0, u8::from),
    }
}

/// Counts the legal moves whose key is before `target`.
pub(crate) fn encode_move(position: &Chess, target: Move) -> Result<u8, StoreError> {
    let legal = position.legal_moves();
    let target_key = move_key(target);
    let mut found = false;
    let mut before = 0_usize;
    for candidate in legal.iter() {
        if *candidate == target {
            found = true;
        }
        if move_key(*candidate) < target_key {
            before = before.saturating_add(1);
        }
    }
    if !found || before >= usize::from(NO_MOVE_BYTE) {
        return Err(StoreError::InvalidMove);
    }
    u8::try_from(before).map_err(|_| StoreError::InvalidMove)
}

/// Selects the legal move with exactly `byte` moves before it in key order.
pub(crate) fn decode_move(position: &Chess, byte: u8) -> Result<Move, StoreError> {
    let mut legal: Vec<Move> = position.legal_moves().iter().copied().collect();
    let index = usize::from(byte);
    if index >= legal.len() {
        return Err(StoreError::InvalidMove);
    }
    let (_, selected, _) =
        legal.select_nth_unstable_by_key(index, |candidate| move_key(*candidate));
    Ok(*selected)
}
