//! Fast path for games that are only a tag header and a legal main line.

use shakmaty::{Chess, Move, MoveList, Position};

use crate::game_tree::{Outcome, StartPosition, Tag};

use super::parse_move_token::{
    is_ep_marker, parse_dollar_glyph, parse_glyph, parse_move_with_legal, strip_glyphs,
    strip_move_number,
};
use super::read_tags::read_header;

/// A plain game with its main-line moves already encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlainGame {
    /// All tags in source order, including derived start tags.
    pub tags: Vec<Tag>,
    /// Starting position.
    pub start: StartPosition,
    /// Outcome after reading all result tokens.
    pub outcome: Outcome,
    /// Encoded main-line moves in order.
    pub moves: Vec<u8>,
}

/// Parses and encodes a game without comments, glyphs, variations or unread.
///
/// The caller supplies the move byte numbering for a generated legal move list.
/// Returns `Ok(None)` when the full parser is needed, including for damage.
///
/// # Errors
///
/// Returns the caller's encoding error.
pub fn parse_plain_game<E>(
    text: &str,
    encode_move: impl FnMut(&MoveList, Move) -> Result<u8, E>,
) -> Result<Option<PlainGame>, E> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let header = read_header(body);
    if header.failure.is_some() || !header.leading_escapes.is_empty() {
        return Ok(None);
    }
    let mut state = PlainState {
        position: header.start.position().clone(),
        moves: Vec::with_capacity(body.len() / 8),
        outcome: header.outcome,
        encode_move,
    };
    let bytes = body.as_bytes();
    let mut pos = header.movetext_start;
    while let Some(byte) = bytes.get(pos) {
        if byte.is_ascii_whitespace() {
            pos += 1;
            continue;
        }
        let start = pos;
        while let Some(&byte) = bytes.get(pos) {
            if byte.is_ascii_whitespace() || is_special(byte) {
                break;
            }
            if byte >= 0x80 {
                return Ok(None);
            }
            pos += 1;
        }
        if is_special(*byte) {
            return Ok(None);
        }
        let Some(word) = body.get(start..pos) else {
            return Ok(None);
        };
        if !state.visit(word.trim())? {
            return Ok(None);
        }
    }
    let PlainState { moves, outcome, .. } = state;
    Ok(Some(PlainGame {
        tags: header.tags,
        start: header.start,
        outcome,
        moves,
    }))
}

struct PlainState<F> {
    position: Chess,
    moves: Vec<u8>,
    outcome: Outcome,
    encode_move: F,
}

impl<E, F: FnMut(&MoveList, Move) -> Result<u8, E>> PlainState<F> {
    fn visit(&mut self, word: &str) -> Result<bool, E> {
        if let Some(result) = Outcome::from_token(word) {
            self.outcome = result;
            return Ok(true);
        }
        if is_ep_marker(word) {
            return Ok(true);
        }
        if parse_dollar_glyph(word).is_some()
            || word.starts_with('$')
            || parse_glyph(word).is_some()
        {
            return Ok(false);
        }
        let without_number = strip_move_number(word);
        if without_number.is_empty() {
            return Ok(true);
        }
        let (move_text, glyphs) = strip_glyphs(without_number);
        if !glyphs.is_empty() {
            return Ok(false);
        }
        if move_text.is_empty() {
            return Ok(true);
        }
        let legal = self.position.legal_moves();
        let Some(chess_move) = parse_move_with_legal(&self.position, &legal, move_text) else {
            return Ok(false);
        };
        self.moves.push((self.encode_move)(&legal, chess_move)?);
        self.position.play_unchecked(chess_move);
        Ok(true)
    }
}

fn is_special(byte: u8) -> bool {
    matches!(byte, b'%' | b'{' | b'}' | b';' | b'(' | b')' | b'$')
}
