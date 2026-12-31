//! Turns PGN text into game trees without losing unread text.
//!
//! [`split_games`] finds the byte ranges of all games in a file so a caller
//! can replace one game without touching the rest. Parsing never fails because
//! of the content: illegal moves and unsupported starts leave the rest as
//! [`Node::unread`](crate::game_tree::Node::unread) and produce a
//! [`ParseNote`].

mod parse_game;
mod parse_move_token;
mod parse_movetext;
mod parse_plain;
mod read_movetext;
mod read_tags;
mod read_text;
mod split_games;

pub use parse_game::{parse_game, parse_pgn};
pub use parse_plain::{PlainGame, parse_plain_game};
pub use read_tags::{fallback_start_from_tags, read_tags, start_from_tags};
pub use read_text::{decode_byte, decode_text};
pub use split_games::split_games;

use crate::game_tree::GameTree;

/// Why a piece of PGN text was kept as unread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseNoteKind {
    /// The FEN tag could not be built into a position.
    InvalidFen,
    /// The Variant tag names a variant this parser does not play.
    UnsupportedVariant,
    /// A move or token could not be understood.
    IllegalMove,
    /// A `{` comment had no closing `}` before the next game.
    UnterminatedComment,
}

/// A place in the source text that could not be understood.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseNote {
    /// Byte offset into the parsed text.
    pub offset: usize,
    /// What went wrong.
    pub kind: ParseNoteKind,
}

/// A parsed game and its notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedGame {
    /// The parsed tree.
    pub tree: GameTree,
    /// Notes in source order.
    pub notes: Vec<ParseNote>,
}

#[cfg(test)]
mod tests;
