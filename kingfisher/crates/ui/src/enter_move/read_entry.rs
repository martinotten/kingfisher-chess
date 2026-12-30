//! Live validation and parsing of typed SAN and UCI moves.

use shakmaty::{Chess, Move, Position, san::San, uci::UciMove};

use super::resolve_intent::EntryValidation;

fn parse_exact(position: &Chess, text: &str) -> Option<Move> {
    if let Ok(uci) = text.parse::<UciMove>()
        && let Ok(moves) = uci.to_move(position)
        && position.is_legal(moves)
    {
        return Some(moves);
    }
    if let Ok(san) = San::from_ascii(text.as_bytes())
        && let Ok(moves) = san.to_move(position)
        && position.is_legal(moves)
    {
        return Some(moves);
    }
    None
}

fn legal_formats(position: &Chess, moves: &[Move]) -> Vec<String> {
    let mode = position.castles().mode();
    let mut formats = Vec::with_capacity(moves.len() * 2);
    for moves in moves {
        formats.push(moves.to_uci(mode).to_string());
        formats.push(San::from_move(position, *moves).to_string());
    }
    formats
}

fn is_incomplete(position: &Chess, moves: &[Move], text: &str) -> bool {
    legal_formats(position, moves)
        .iter()
        .any(|format| format.starts_with(text))
}

/// Validates typed SAN or UCI text against the current position.
pub(crate) fn validate(position: &Chess, moves: &[Move], text: &str) -> EntryValidation {
    if text.is_empty() {
        return EntryValidation::Empty;
    }
    if let Some(moves) = parse_exact(position, text) {
        return EntryValidation::Valid(moves);
    }
    if is_incomplete(position, moves, text) {
        return EntryValidation::Incomplete;
    }
    EntryValidation::Invalid
}
