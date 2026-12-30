//! Decoding stored rows back to lossless PGN and game trees.

use std::num::NonZeroU32;

use kingfisher_domain::game_tree::{GameTree, Outcome, Tag};
use kingfisher_domain::parse_pgn::parse_game;
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Color, Position};

use super::describe_game::{NO_MOVE_BYTE, StoredGame};
use super::encode_tags;
use super::error::StoreError;

/// Decodes a tag blob written by the store.
pub fn decode_tags(bytes: &[u8]) -> Result<Vec<Tag>, StoreError> {
    encode_tags::decode_tags_inner(bytes)
}

/// Decodes one stored row to PGN without rebuilding a game tree.
pub fn decode_stored_pgn(
    tags_blob: &[u8],
    moves: &[u8],
    movetext: Option<&str>,
    outcome: Outcome,
) -> Result<String, StoreError> {
    let decoded_tags = encode_tags::decode_tags_inner(tags_blob)?;
    decode_parts(&decoded_tags, moves, movetext, outcome)
}

impl StoredGame {
    /// Writes the stored game back as PGN with everything the parser kept.
    pub fn to_pgn(&self) -> Result<String, StoreError> {
        decode_parts(
            &self.tags,
            &self.moves,
            self.movetext.as_deref(),
            self.outcome,
        )
    }

    /// Rebuilds the parsed game tree from this stored game.
    pub fn to_tree(&self) -> Result<GameTree, StoreError> {
        let pgn = self.to_pgn()?;
        Ok(parse_game(&pgn).tree)
    }
}

fn decode_parts(
    tags: &[Tag],
    moves: &[u8],
    movetext: Option<&str>,
    outcome: Outcome,
) -> Result<String, StoreError> {
    let header = encode_tags::format_tag_header(tags);
    match movetext {
        Some(text) => Ok(format!("{header}{text}")),
        None => build_plain_pgn(&header, moves, outcome),
    }
}

fn build_plain_pgn(header: &str, moves: &[u8], outcome: Outcome) -> Result<String, StoreError> {
    let start = parse_game(header).tree.start().position().clone();
    let mut position = start;
    let mut fullmove = position.fullmoves();
    let mut tokens = Vec::with_capacity(moves.len());
    for (index, byte) in moves.iter().enumerate() {
        let white = position.turn() == Color::White;
        let (san, next) = apply_byte(position, *byte)?;
        tokens.push(format_token(white, index == 0, fullmove, &san));
        if !white {
            fullmove = next_fullmove(fullmove);
        }
        position = next;
    }
    let mut out = String::with_capacity(header.len() + moves.len() * 5 + 4);
    out.push_str(header);
    out.push_str(&tokens.join(" "));
    if !tokens.is_empty() {
        out.push(' ');
    }
    out.push_str(outcome.as_str());
    Ok(out)
}

fn format_token(white: bool, first: bool, fullmove: NonZeroU32, san: &str) -> String {
    match (white, first) {
        (true, _) => format!("{}. {san}", fullmove.get()),
        (false, true) => format!("{}... {san}", fullmove.get()),
        (false, false) => san.to_owned(),
    }
}

fn apply_byte(position: Chess, byte: u8) -> Result<(String, Chess), StoreError> {
    if byte == NO_MOVE_BYTE {
        let next = position.swap_turn().map_err(|_| StoreError::InvalidMove)?;
        return Ok(("--".to_owned(), next));
    }
    let legal = position.legal_moves();
    let chess_move = legal
        .get(usize::from(byte))
        .copied()
        .ok_or(StoreError::InvalidMove)?;
    let san = SanPlus::from_move(position.clone(), chess_move).to_string();
    let next = position
        .play(chess_move)
        .map_err(|_| StoreError::InvalidMove)?;
    Ok((san, next))
}

fn next_fullmove(current: NonZeroU32) -> NonZeroU32 {
    NonZeroU32::new(current.get().saturating_add(1)).unwrap_or(NonZeroU32::MAX)
}
