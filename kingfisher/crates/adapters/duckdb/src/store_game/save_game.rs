//! Encoding a parsed game into filter columns, move bytes and tag blobs.

use kingfisher_domain::game_tree::{GameTree, Node, Outcome, Step};
use kingfisher_domain::parse_pgn::{parse_plain_game, start_from_tags};
use kingfisher_domain::write_pgn::{PgnOptions, format_tree_header, write_pgn};
use sha2::{Digest, Sha256};
use shakmaty::{Chess, Position};

use super::describe_game::{NO_MOVE_BYTE, StoredGame};
use super::encode_tags;
use super::error::StoreError;
use super::read_columns;
use super::sort_moves;

/// Encodes a tree that already came from [`parse_game`](kingfisher_domain::parse_pgn::parse_game).
pub fn encode_parsed_tree(tree: &GameTree) -> Result<StoredGame, StoreError> {
    let moves = encode_main_line(tree)?;
    let movetext = if is_plain(tree) {
        None
    } else {
        Some(extract_movetext(tree))
    };
    encode_parts(EncodedParts {
        tags: tree.tags(),
        start_is_standard: tree.start().is_standard(),
        start_fen: tree.start().fen(),
        outcome: tree.outcome(),
        moves,
        movetext,
    })
}

/// Encodes a plain game in one parsing pass, or returns `None` when the full
/// parser is needed.
///
/// # Errors
///
/// Returns a storage error when the generated moves cannot be encoded.
pub fn encode_plain_pgn(text: &str) -> Result<Option<StoredGame>, StoreError> {
    let Some(plain) = parse_plain_game(text, |legal, chess_move| {
        sort_moves::encode_legal_move(legal, chess_move)
    })?
    else {
        return Ok(None);
    };
    Ok(Some(encode_parts(EncodedParts {
        tags: &plain.tags,
        start_is_standard: plain.start.is_standard(),
        start_fen: plain.start.fen(),
        outcome: plain.outcome,
        moves: plain.moves,
        movetext: None,
    })?))
}

struct EncodedParts<'a> {
    tags: &'a [kingfisher_domain::game_tree::Tag],
    start_is_standard: bool,
    start_fen: &'a str,
    outcome: Outcome,
    moves: Vec<u8>,
    movetext: Option<String>,
}

fn encode_parts(parts: EncodedParts<'_>) -> Result<StoredGame, StoreError> {
    let EncodedParts {
        tags,
        start_is_standard,
        start_fen,
        outcome,
        moves,
        movetext,
    } = parts;
    let columns = read_columns::extract(tags, start_is_standard, start_fen, outcome);
    let (tag_names, tag_values) = encode_tags::encode_tag_blobs(tags, &columns);
    let fingerprint = fingerprint(outcome, tags, &moves, movetext.as_deref());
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
        tag_names,
        tag_values,
        movetext,
        outcome,
        fingerprint,
    })
}

/// Truncated 32-bit Zobrist hash of a position, ignoring the clocks.
pub fn position_hash(position: &Chess) -> u32 {
    position
        .zobrist_hash::<shakmaty::zobrist::Zobrist64>(shakmaty::EnPassantMode::Legal)
        .0 as u32
}

fn encode_main_line(tree: &GameTree) -> Result<Vec<u8>, StoreError> {
    let mut ids = tree.main_line();
    let mut previous = ids.next().ok_or(StoreError::Damaged)?;
    let mut moves = Vec::new();
    for current in ids {
        let node = tree.node(previous).ok_or(StoreError::Damaged)?;
        let child = tree.node(current).ok_or(StoreError::Damaged)?;
        let step = child.step().ok_or(StoreError::Damaged)?;
        moves.push(encode_step(node.position(), step)?);
        previous = current;
    }
    Ok(moves)
}

fn encode_step(position: &Chess, step: Step) -> Result<u8, StoreError> {
    match step {
        Step::Null => Ok(NO_MOVE_BYTE),
        Step::Move(chess_move) => sort_moves::encode_move(position, chess_move),
    }
}

fn is_plain(tree: &GameTree) -> bool {
    start_is_readable(tree)
        && tree
            .main_line()
            .all(|id| tree.node(id).is_some_and(node_is_plain))
}

fn start_is_readable(tree: &GameTree) -> bool {
    start_from_tags(tree.tags()).is_some()
}

fn node_is_plain(node: &Node) -> bool {
    node.children().len() <= 1
        && node.comments().is_empty()
        && node.starting_comments().is_empty()
        && node.glyphs().is_empty()
        && node.unread().is_empty()
}

fn extract_movetext(tree: &GameTree) -> String {
    let full = write_pgn(tree, PgnOptions::default());
    let header = format_tree_header(tree);
    full.strip_prefix(&header).unwrap_or(&full).to_owned()
}

fn fingerprint(
    outcome: Outcome,
    tags: &[kingfisher_domain::game_tree::Tag],
    moves: &[u8],
    movetext: Option<&str>,
) -> u64 {
    let mut hasher = Sha256::new();
    hash_chunk(&mut hasher, outcome.as_str().as_bytes());
    let mut tags_len = 4_usize;
    for tag in tags {
        tags_len = tags_len
            .saturating_add(4)
            .saturating_add(tag.name.len())
            .saturating_add(4)
            .saturating_add(tag.value.len());
    }
    hasher.update((tags_len as u64).to_le_bytes());
    hasher.update((tags.len() as u32).to_le_bytes());
    for tag in tags {
        hasher.update((tag.name.len() as u32).to_le_bytes());
        hasher.update(tag.name.as_bytes());
        hasher.update((tag.value.len() as u32).to_le_bytes());
        hasher.update(tag.value.as_bytes());
    }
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
