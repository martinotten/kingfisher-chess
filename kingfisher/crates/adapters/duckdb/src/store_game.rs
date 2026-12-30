//! Lossless conversion between a parsed game and its database row.
//!
//! A plain main line is stored as one byte per move (the index into the
//! position's ordered legal moves; `255` is a null move) and has no movetext.
//! Games with variations, comments, glyphs, shapes or unread text also keep
//! their canonical PGN movetext. Every tag is kept as written, in order, in a
//! length-prefixed binary blob.
//!
//! The positions table stores a 32-bit truncated Zobrist hash of every
//! distinct main-line position. For 10 million games of about 80 plies this
//! is about 810 million rows. With 32 bits the expected number of colliding
//! pairs is `n * (n - 1) / (2 * 2^32)`, about 76 million pairs, and a lookup
//! returns on average `0.19` extra candidate rows besides the real matches.
//! That collision rate is cheap because every candidate is verified by
//! replaying the game; a 64-bit hash would add four bytes to every position
//! row without changing the result.

mod describe_game;
mod encode_tags;
mod error;
mod load_game;
mod read_columns;
mod save_game;
mod sort_moves;

#[cfg(test)]
mod tests;

pub use describe_game::{NO_MOVE_BYTE, StoredGame, StoredPosition};
pub use error::StoreError;
pub use load_game::{decode_stored_pgn, decode_tags};
pub use save_game::{encode_parsed_tree, encode_pgn, encode_tree, position_hash};
