//! Lossless conversion between a parsed game and its database row.
//!
//! A plain main line is stored as one byte per move in the explicit
//! `(from, to, promotion)` order and has no movetext. Games with variations,
//! comments, glyphs, shapes or unread text also keep their canonical PGN
//! movetext. Tag names and only the tag values not represented by a column are
//! stored in compact blobs. Positions are not stored here; they are a derived
//! index built by replaying the moves.

mod describe_game;
mod encode_tags;
mod error;
mod load_game;
mod read_columns;
mod read_row;
mod replay_game;
mod save_game;
mod sort_moves;
mod write_row;

#[cfg(test)]
mod tests;

pub use describe_game::{NO_MOVE_BYTE, StoredColumns, StoredGame, StoredPosition, StoredRow};
pub use error::StoreError;
pub(crate) use read_row::{
    CANDIDATE_ROW_COLUMNS, STORED_ROW_COLUMNS, read_candidate_row, read_stored_row,
};
pub(crate) use replay_game::{
    IndexReplay, ReplayFields, ReplayScratch, walk_replay_fields, walk_stored_row,
};
pub use save_game::{encode_parsed_tree, encode_plain_pgn, position_hash};
pub(crate) use sort_moves::ordered_legal_moves;
