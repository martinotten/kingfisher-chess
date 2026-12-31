//! Decoding stored rows back to lossless PGN and game trees.

use std::num::NonZeroU32;

use kingfisher_domain::game_tree::{GameTree, Outcome, Tag};
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::write_pgn::format_tag_header;
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Color, Position};

use super::describe_game::{NO_MOVE_BYTE, StoredGame, StoredRow};
use super::error::StoreError;
use super::replay_game;
use super::sort_moves;

impl StoredGame {
    /// Writes the stored game back as PGN with everything the parser kept.
    pub fn to_pgn(&self) -> Result<String, StoreError> {
        let tags = self.tags()?;
        format_stored(&tags, &self.moves, self.movetext.as_deref(), self.outcome)
    }

    /// Rebuilds the parsed game tree from this stored game.
    pub fn to_tree(&self) -> Result<GameTree, StoreError> {
        Ok(parse_game(&self.to_pgn()?).tree)
    }

    /// Replays the main line and returns distinct positions in order.
    pub fn positions(&self) -> Result<Vec<super::StoredPosition>, StoreError> {
        replay_game::replay_stored(self)
    }
}

impl StoredRow {
    /// Writes the stored row back as PGN with everything the parser kept.
    pub fn to_pgn(&self) -> Result<String, StoreError> {
        let tags = self.tags()?;
        format_stored(
            &tags,
            &self.moves,
            self.movetext.as_deref(),
            self.columns.outcome,
        )
    }

    /// Rebuilds the parsed game tree from this stored row.
    pub fn to_tree(&self) -> Result<GameTree, StoreError> {
        Ok(parse_game(&self.to_pgn()?).tree)
    }

    /// Replays the main line and returns distinct positions in order.
    pub fn positions(&self) -> Result<Vec<super::StoredPosition>, StoreError> {
        let tags = self.tags()?;
        replay_game::replay_positions(&tags, &self.moves)
    }
}

fn format_stored(
    tags: &[Tag],
    moves: &[u8],
    movetext: Option<&str>,
    outcome: Outcome,
) -> Result<String, StoreError> {
    let header = format_tag_header(tags);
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
    let chess_move = sort_moves::decode_move(&position, byte)?;
    let san = SanPlus::from_move(position.clone(), chess_move).to_string();
    let mut next = position;
    next.play_unchecked(chess_move);
    Ok((san, next))
}

fn next_fullmove(current: NonZeroU32) -> NonZeroU32 {
    NonZeroU32::new(current.get().saturating_add(1)).unwrap_or(NonZeroU32::MAX)
}
