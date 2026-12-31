//! Replaying stored moves to produce the derived position index rows.

use kingfisher_domain::game_tree::{Step, Tag};
use kingfisher_domain::parse_pgn::{fallback_start_from_tags, start_from_tags};
use shakmaty::zobrist::Zobrist64;
use shakmaty::{Chess, EnPassantMode, Position};

use super::describe_game::{NO_MOVE_BYTE, StoredGame, StoredPosition};
use super::encode_tags;
use super::error::StoreError;
use super::sort_moves;

/// Borrowed fields of one index row being replayed.
#[derive(Clone, Copy)]
pub(crate) struct IndexReplay<'a> {
    pub(crate) moves: &'a [u8],
    pub(crate) start_fen: Option<&'a str>,
    pub(crate) tag_names: &'a [u8],
    pub(crate) tag_values: &'a [u8],
}

/// Reusable buffers for replaying many index games in one worker.
#[derive(Default)]
pub(crate) struct ReplayScratch {
    seen: Vec<u32>,
    positions: Vec<StoredPosition>,
}

impl ReplayScratch {
    /// Replays one index row and returns its distinct positions.
    pub(crate) fn replay_index_game(
        &mut self,
        row: IndexReplay<'_>,
    ) -> Result<&[StoredPosition], StoreError> {
        let variant = encode_tags::read_stored_tag_value(row.tag_names, row.tag_values, "Variant")?;
        let position = start_chess(row.start_fen, variant.as_deref())?;
        self.replay_position(position, row.moves)?;
        Ok(&self.positions)
    }

    fn replay_position(&mut self, mut position: Chess, moves: &[u8]) -> Result<(), StoreError> {
        self.seen.clear();
        self.positions.clear();
        let mut full_hash = position.zobrist_hash::<Zobrist64>(EnPassantMode::Legal);
        for &byte in moves {
            let hash = full_hash.0 as u32;
            if !self.seen.contains(&hash) {
                self.seen.push(hash);
                self.positions.push(StoredPosition {
                    hash,
                    next_move: byte,
                });
            }
            (position, full_hash) = advance(position, full_hash, byte)?;
        }
        let hash = full_hash.0 as u32;
        if !self.seen.contains(&hash) {
            self.positions.push(StoredPosition {
                hash,
                next_move: NO_MOVE_BYTE,
            });
        }
        Ok(())
    }
}

/// Replays a stored game and returns distinct positions in order.
pub(crate) fn replay_stored(game: &StoredGame) -> Result<Vec<StoredPosition>, StoreError> {
    let tags = game.tags()?;
    replay_positions(&tags, &game.moves)
}

/// Walks one stored row position by position, stopping when `visit` says so.
pub(crate) fn walk_stored_row(
    row: &super::describe_game::StoredRow,
    visit: impl FnMut(&Chess, Option<&Step>, u32) -> bool,
) -> Result<Option<u32>, StoreError> {
    walk_replay_fields(
        ReplayFields {
            start_fen: row.columns.start_fen.as_deref(),
            moves: &row.moves,
            tag_names: &row.tag_names,
            tag_values: &row.tag_values,
        },
        visit,
    )
}

/// Borrowed replay fields of one game.
#[derive(Clone, Copy)]
pub(crate) struct ReplayFields<'a> {
    pub(crate) start_fen: Option<&'a str>,
    pub(crate) moves: &'a [u8],
    pub(crate) tag_names: &'a [u8],
    pub(crate) tag_values: &'a [u8],
}

/// Walks replay fields position by position, stopping when `visit` says so.
pub(crate) fn walk_replay_fields(
    fields: ReplayFields<'_>,
    mut visit: impl FnMut(&Chess, Option<&Step>, u32) -> bool,
) -> Result<Option<u32>, StoreError> {
    let variant =
        encode_tags::read_stored_tag_value(fields.tag_names, fields.tag_values, "Variant")?;
    let mut position = start_chess(fields.start_fen, variant.as_deref())?;
    for (index, &byte) in fields.moves.iter().enumerate() {
        let step = if byte == NO_MOVE_BYTE {
            Step::Null
        } else {
            Step::Move(sort_moves::decode_move(&position, byte)?)
        };
        let ply = u32::try_from(index).map_err(|_| StoreError::Damaged)?;
        if visit(&position, Some(&step), ply) {
            return Ok(Some(ply));
        }
        position = match step {
            Step::Move(chess_move) => {
                position.play_unchecked(chess_move);
                position
            }
            Step::Null => position.swap_turn().map_err(|_| StoreError::InvalidMove)?,
        };
    }
    let ply = u32::try_from(fields.moves.len()).map_err(|_| StoreError::Damaged)?;
    if visit(&position, None, ply) {
        Ok(Some(ply))
    } else {
        Ok(None)
    }
}

/// Replays moves from a tag list.
pub(crate) fn replay_positions(
    tags: &[Tag],
    moves: &[u8],
) -> Result<Vec<StoredPosition>, StoreError> {
    let start = start_from_tags(tags).ok_or(StoreError::Damaged)?;
    let mut scratch = ReplayScratch::default();
    scratch.replay_position(start.position().clone(), moves)?;
    Ok(scratch.positions)
}

/// Builds the starting chess position for index replay from FEN and variant.
pub(crate) fn start_chess(
    start_fen: Option<&str>,
    variant: Option<&str>,
) -> Result<Chess, StoreError> {
    if start_fen.is_none() && variant.is_none() {
        return Ok(Chess::new());
    }
    let mut tags = Vec::new();
    if let Some(fen) = start_fen {
        tags.push(Tag::new("FEN", fen));
    }
    if let Some(variant) = variant {
        tags.push(Tag::new("Variant", variant));
    }
    let start = start_from_tags(&tags).unwrap_or_else(|| fallback_start_from_tags(&tags));
    Ok(start.position().clone())
}

fn advance(
    mut position: Chess,
    full_hash: Zobrist64,
    byte: u8,
) -> Result<(Chess, Zobrist64), StoreError> {
    if byte == NO_MOVE_BYTE {
        let swapped = position.swap_turn().map_err(|_| StoreError::InvalidMove)?;
        let hash = swapped.zobrist_hash::<Zobrist64>(EnPassantMode::Legal);
        return Ok((swapped, hash));
    }
    let chess_move = sort_moves::decode_move(&position, byte)?;
    let updated =
        position.update_zobrist_hash::<Zobrist64>(full_hash, chess_move, EnPassantMode::Legal);
    position.play_unchecked(chess_move);
    let hash = match updated {
        Some(hash) => hash,
        None => position.zobrist_hash::<Zobrist64>(EnPassantMode::Legal),
    };
    Ok((position, hash))
}
