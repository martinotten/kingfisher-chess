//! Parsing one PGN move token: annotation glyphs, move numbers and moves.

mod parse_glyph;
mod parse_moves_text;
mod parse_san;

pub(super) use parse_glyph::{parse_dollar_glyph, parse_glyph, strip_glyphs};
pub(super) use parse_moves_text::{is_ep_marker, looks_like_move, strip_move_number};
pub(super) use parse_san::{parse_move_with_legal, parse_step};

#[cfg(test)]
mod tests;
