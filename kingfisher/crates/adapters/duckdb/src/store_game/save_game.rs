//! Encoding a parsed game into filter columns, move bytes and positions.

use std::collections::HashSet;

use kingfisher_domain::game_tree::{
    GameTree, Node, NodeId, Outcome, StartPosition, Step, INITIAL_FEN,
};
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};
use sha2::{Digest, Sha256};
use shakmaty::zobrist::Zobrist64;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Position};

use super::error::StoreError;
use super::describe_game::{NO_MOVE_BYTE, StoredGame, StoredPosition};
use super::encode_tags;
use super::read_columns;

/// Parses one PGN game and encodes it for storage.
pub fn encode_pgn(pgn: &str) -> Result<StoredGame, StoreError> {
    let parsed = parse_game(pgn);
    encode_parsed_tree(&parsed.tree)
}

/// Encodes an arbitrary tree by normalising it through PGN first.
pub fn encode_tree(tree: &GameTree) -> Result<StoredGame, StoreError> {
    let written = write_pgn(tree, PgnOptions::default());
    encode_pgn(&written)
}

/// Encodes a tree that already came from [`parse_game`].
pub fn encode_parsed_tree(tree: &GameTree) -> Result<StoredGame, StoreError> {
    let columns = read_columns::extract(
        tree.tags(),
        tree.start().is_standard(),
        tree.start().fen(),
    );
    let (moves, positions) = encode_main_line(tree)?;
    let movetext = if is_plain(tree) {
        None
    } else {
        Some(extract_movetext(tree)?)
    };
    let blob = encode_tags::encode_tags(tree.tags());
    let outcome = tree.outcome();
    let fingerprint = fingerprint(outcome, &blob, &moves, movetext.as_deref());
    let ply_count = u32::try_from(moves.len()).map_err(|_| StoreError::Damaged)?;
    Ok(StoredGame {
        white: columns.white,
        white_rating: columns.white_rating,
        white_title: columns.white_title,
        black: columns.black,
        black_rating: columns.black_rating,
        black_title: columns.black_title,
        event: columns.event,
        site: columns.site,
        round: columns.round,
        date: columns.date,
        date_key: columns.date_key,
        time_control: columns.time_control,
        ply_count,
        start_fen: columns.start_fen,
        moves,
        tags: tree.tags().to_vec(),
        movetext,
        outcome,
        fingerprint,
        positions,
    })
}

/// Truncated 32-bit Zobrist hash of a position, ignoring the clocks.
pub fn position_hash(position: &Chess) -> u32 {
    full_position_hash(position) as u32
}

fn full_position_hash(position: &Chess) -> u64 {
    position.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0
}

fn encode_main_line(tree: &GameTree) -> Result<(Vec<u8>, Vec<StoredPosition>), StoreError> {
    let ids: Vec<NodeId> = tree.main_line().collect();
    let mut moves = Vec::with_capacity(ids.len().saturating_sub(1));
    let mut positions = Vec::with_capacity(ids.len());
    let mut seen = HashSet::with_capacity(ids.len());
    for (index, id) in ids.iter().enumerate() {
        let node = tree.node(*id).ok_or(StoreError::Damaged)?;
        let next_byte = match ids.get(index + 1) {
            Some(child_id) => {
                let child = tree.node(*child_id).ok_or(StoreError::Damaged)?;
                let step = child.step().ok_or(StoreError::Damaged)?;
                let byte = encode_step(node.position(), step)?;
                moves.push(byte);
                byte
            }
            None => NO_MOVE_BYTE,
        };
        let hash = full_position_hash(node.position());
        // A repeated position keeps the next move of its first occurrence.
        if seen.insert(hash) {
            positions.push(StoredPosition {
                hash: hash as u32,
                next_move: next_byte,
            });
        }
    }
    Ok((moves, positions))
}

fn encode_step(position: &Chess, step: Step) -> Result<u8, StoreError> {
    match step {
        Step::Null => Ok(NO_MOVE_BYTE),
        Step::Move(chess_move) => {
            let index = position
                .legal_moves()
                .iter()
                .position(|candidate| *candidate == chess_move)
                .ok_or(StoreError::InvalidMove)?;
            if index >= usize::from(NO_MOVE_BYTE) {
                return Err(StoreError::InvalidMove);
            }
            Ok(index as u8)
        }
    }
}

fn is_plain(tree: &GameTree) -> bool {
    start_is_readable(tree)
        && tree
            .main_line()
            .all(|id| tree.node(id).is_some_and(node_is_plain))
}

fn start_is_readable(tree: &GameTree) -> bool {
    let variant = tag_value(tree.tags(), "Variant");
    let mode = match variant.map(|value| value.trim().to_ascii_lowercase()) {
        None => None,
        Some(name) if is_chess960_name(&name) => Some(CastlingMode::Chess960),
        Some(name)
            if matches!(name.as_str(), "" | "standard" | "chess") =>
        {
            None
        }
        Some(_) => return false,
    };
    let fen = tag_value(tree.tags(), "FEN");
    match (fen, mode) {
        (Some(fen), Some(mode)) => {
            StartPosition::from_fen_with_mode(fen, mode).is_ok()
        }
        (Some(fen), None) => StartPosition::from_fen(fen).is_ok(),
        (None, Some(mode)) => {
            StartPosition::from_fen_with_mode(INITIAL_FEN, mode).is_ok()
        }
        (None, None) => true,
    }
}

fn is_chess960_name(name: &str) -> bool {
    matches!(
        name,
        "chess960"
            | "fischerandom"
            | "fischerrandom"
            | "fischer random"
            | "fischer-random"
    )
}

fn tag_value<'a>(
    tags: &'a [kingfisher_domain::game_tree::Tag],
    name: &str,
) -> Option<&'a str> {
    tags.iter()
        .find(|tag| tag.name == name)
        .map(|tag| tag.value.as_str())
}

fn node_is_plain(node: &Node) -> bool {
    node.children().len() <= 1
        && node.comments().is_empty()
        && node.starting_comments().is_empty()
        && node.glyphs().is_empty()
        && node.unread().is_empty()
}

fn extract_movetext(tree: &GameTree) -> Result<String, StoreError> {
    let full = write_pgn(tree, PgnOptions::default());
    let header = encode_tags::format_tag_header(tree.tags());
    full.strip_prefix(&header)
        .map(str::to_owned)
        .ok_or(StoreError::Damaged)
}

fn fingerprint(
    outcome: Outcome,
    tags_blob: &[u8],
    moves: &[u8],
    movetext: Option<&str>,
) -> u64 {
    let mut hasher = Sha256::new();
    hash_chunk(&mut hasher, outcome.as_str().as_bytes());
    hash_chunk(&mut hasher, tags_blob);
    hash_chunk(&mut hasher, moves);
    match movetext {
        Some(text) => {
            hasher.update([1]);
            hash_chunk(&mut hasher, text.as_bytes());
        }
        None => hasher.update([0]),
    }
    hasher
        .finalize()
        .iter()
        .take(8)
        .fold(0_u64, |acc, byte| (acc >> 8) | (u64::from(*byte) << 56))
}

fn hash_chunk(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}
