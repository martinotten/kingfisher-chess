//! Replaying stored moves to produce the derived position index rows.

use std::collections::HashSet;

use kingfisher_domain::game_tree::{StartPosition, Tag};
use kingfisher_domain::parse_pgn::{fallback_start_from_tags, start_from_tags};
use shakmaty::Position;

use super::describe_game::{NO_MOVE_BYTE, StoredGame, StoredPosition};
use super::encode_tags;
use super::error::StoreError;
use super::save_game::position_hash;
use super::sort_moves;

/// Replays a stored game and returns distinct positions in order.
pub(crate) fn replay_stored(game: &StoredGame) -> Result<Vec<StoredPosition>, StoreError> {
    let tags = game.tags()?;
    replay_positions(&tags, &game.moves)
}

/// Replays an index row's moves from its stored columns and tag blobs.
pub(crate) fn replay_index_game(
    moves: &[u8],
    start_fen: Option<&str>,
    tag_names: &[u8],
    tag_values: &[u8],
) -> Result<Vec<StoredPosition>, StoreError> {
    let variant = encode_tags::read_stored_tag_value(tag_names, tag_values, "Variant")?;
    let start = start_for_index(start_fen, variant.as_deref())?;
    replay_from_start(&start, moves)
}

/// Replays moves from a tag list.
pub(crate) fn replay_positions(
    tags: &[Tag],
    moves: &[u8],
) -> Result<Vec<StoredPosition>, StoreError> {
    let start = start_from_tags(tags).ok_or(StoreError::Damaged)?;
    replay_from_start(&start, moves)
}

/// Builds the start position for index replay from FEN and variant columns.
pub(crate) fn start_for_index(
    start_fen: Option<&str>,
    variant: Option<&str>,
) -> Result<StartPosition, StoreError> {
    let mut tags = Vec::new();
    if let Some(fen) = start_fen {
        tags.push(Tag::new("FEN", fen));
    }
    if let Some(variant) = variant {
        tags.push(Tag::new("Variant", variant));
    }
    Ok(start_from_tags(&tags).unwrap_or_else(|| fallback_start_from_tags(&tags)))
}

fn replay_from_start(
    start: &StartPosition,
    moves: &[u8],
) -> Result<Vec<StoredPosition>, StoreError> {
    let mut position = start.position().clone();
    let mut seen = HashSet::new();
    let mut positions = Vec::with_capacity(moves.len().saturating_add(1));
    for &byte in moves {
        let hash = position_hash(&position);
        if seen.insert(hash) {
            positions.push(StoredPosition {
                hash,
                next_move: byte,
            });
        }
        if byte == NO_MOVE_BYTE {
            position = position.swap_turn().map_err(|_| StoreError::InvalidMove)?;
        } else {
            let chess_move = sort_moves::decode_move(&position, byte)?;
            position.play_unchecked(chess_move);
        }
    }
    let hash = position_hash(&position);
    if seen.insert(hash) {
        positions.push(StoredPosition {
            hash,
            next_move: NO_MOVE_BYTE,
        });
    }
    Ok(positions)
}
