//! Stable move numbering independent of shakmaty's move generation order.

use shakmaty::{Chess, Move, MoveList, Position, Square};

use super::error::StoreError;

/// Position of a move in the defined `(from, to, promotion)` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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
    if !found {
        return Err(StoreError::InvalidMove);
    }
    u8::try_from(before).map_err(|_| StoreError::InvalidMove)
}

/// Encodes a move that is known to be in an already generated legal list.
pub(crate) fn encode_legal_move(legal: &MoveList, target: Move) -> Result<u8, StoreError> {
    let target_key = move_key(target);
    let mut before = 0_usize;
    for candidate in legal {
        if move_key(*candidate) < target_key {
            before = before.saturating_add(1);
        }
    }
    u8::try_from(before).map_err(|_| StoreError::InvalidMove)
}

/// Returns the legal moves in the same key order as the move bytes.
pub(crate) fn ordered_legal_moves(position: &Chess) -> Vec<Move> {
    let mut legal: Vec<Move> = position.legal_moves().iter().copied().collect();
    legal.sort_unstable_by_key(|candidate| move_key(*candidate));
    legal
}

/// Selects the legal move with exactly `byte` moves before it in key order.
pub(crate) fn decode_move(position: &Chess, byte: u8) -> Result<Move, StoreError> {
    let mut legal = position.legal_moves();
    let index = usize::from(byte);
    if index >= legal.len() {
        return Err(StoreError::InvalidMove);
    }
    let (_, selected, _) = legal
        .as_mut_slice()
        .select_nth_unstable_by_key(index, |candidate| move_key(*candidate));
    Ok(*selected)
}

#[cfg(test)]
mod tests {
    use shakmaty::Role;

    use super::*;

    #[test]
    fn encoding_a_move_that_is_not_legal_is_rejected() {
        let position = Chess::new();
        let illegal = Move::Normal {
            role: Role::Rook,
            from: Square::A1,
            capture: None,
            to: Square::A8,
            promotion: None,
        };
        assert_eq!(
            encode_move(&position, illegal),
            Err(StoreError::InvalidMove)
        );
    }

    #[test]
    fn decoding_a_byte_without_a_legal_move_is_rejected() {
        let position = Chess::new();
        assert_eq!(decode_move(&position, 200), Err(StoreError::InvalidMove));
    }

    #[test]
    fn keys_order_squares_then_promotion_and_place_drops_last() {
        let normal = Move::Normal {
            role: Role::Pawn,
            from: Square::A7,
            capture: None,
            to: Square::A8,
            promotion: Some(Role::Queen),
        };
        let drop = Move::Put {
            role: Role::Knight,
            to: Square::A1,
        };
        assert_eq!(
            move_key(normal),
            MoveKey {
                from: 48,
                to: 56,
                promotion: 5
            }
        );
        assert!(move_key(drop) > move_key(normal));
        assert_eq!(move_key(drop).promotion, 0);
    }
}
