//! The Polyglot Zobrist hash of a chess position.
//!
//! The 781-entry random table is the standard Polyglot table, stored next to
//! this file as little-endian 64-bit values.

use shakmaty::{CastlingSide, Chess, Color, EnPassantMode, Piece, Position, Role, Square};

const TABLE: &[u8] = include_bytes!("polyglot_keys.bin");
const KEY_COUNT: usize = 781;

/// Computes the Polyglot book key of `position`.
pub fn polyglot_hash(position: &Chess) -> u64 {
    let mut hash = 0_u64;
    for square in Square::ALL {
        if let Some(piece) = position.board().piece_at(square) {
            hash ^= key_at(piece_index(piece) * 64 + square_index(square));
        }
    }
    let castles = position.castles();
    if castles.has(Color::White, CastlingSide::KingSide) {
        hash ^= key_at(768);
    }
    if castles.has(Color::White, CastlingSide::QueenSide) {
        hash ^= key_at(769);
    }
    if castles.has(Color::Black, CastlingSide::KingSide) {
        hash ^= key_at(770);
    }
    if castles.has(Color::Black, CastlingSide::QueenSide) {
        hash ^= key_at(771);
    }
    if let Some(square) = position.ep_square(EnPassantMode::Always) {
        hash ^= key_at(772 + usize::from(square.file() as u8));
    }
    if position.turn() == Color::White {
        hash ^= key_at(780);
    }
    hash
}

fn piece_index(piece: Piece) -> usize {
    let base = match piece.role {
        Role::Pawn => 0,
        Role::Knight => 2,
        Role::Bishop => 4,
        Role::Rook => 6,
        Role::Queen => 8,
        Role::King => 10,
    };
    base + usize::from(piece.color == Color::White)
}

fn square_index(square: Square) -> usize {
    usize::from(square.file() as u8) + 8 * usize::from(square.rank() as u8)
}

fn key_at(index: usize) -> u64 {
    if index >= KEY_COUNT {
        return 0;
    }
    let Some(start) = index.checked_mul(8) else {
        return 0;
    };
    let Some(chunk) = TABLE.get(start..start.saturating_add(8)) else {
        return 0;
    };
    let Ok(bytes) = <[u8; 8]>::try_from(chunk) else {
        return 0;
    };
    u64::from_le_bytes(bytes)
}
