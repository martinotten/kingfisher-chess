//! Plain values of one stored game and its position rows.

use kingfisher_domain::game_tree::{Outcome, Tag};

use super::encode_tags;

/// Sentinel byte for a null move in `moves` and for no legal next move in
/// `positions`. A chess position has at most 218 legal moves, so it never
/// collides with a real move index.
pub const NO_MOVE_BYTE: u8 = 255;

/// One position row of a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoredPosition {
    /// Truncated Zobrist hash of the position.
    pub hash: u32,
    /// Index of the next main-line move, or [`NO_MOVE_BYTE`].
    pub next_move: u8,
}

/// One game encoded for the `games` and `positions` tables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredGame {
    /// White player tag, first occurrence.
    pub white: Option<String>,
    /// White rating parsed from its tag.
    pub white_rating: Option<i32>,
    /// White title tag.
    pub white_title: Option<String>,
    /// Black player tag, first occurrence.
    pub black: Option<String>,
    /// Black rating parsed from its tag.
    pub black_rating: Option<i32>,
    /// Black title tag.
    pub black_title: Option<String>,
    /// Event tag.
    pub event: Option<String>,
    /// Site tag.
    pub site: Option<String>,
    /// Round tag.
    pub round: Option<String>,
    /// Date tag as written.
    pub date: Option<String>,
    /// Sortable numeric form of the date.
    pub date_key: i32,
    /// Time control tag.
    pub time_control: Option<String>,
    /// Main-line length in steps.
    pub ply_count: u32,
    /// FEN of a non-standard start position.
    pub start_fen: Option<String>,
    /// Main-line move bytes.
    pub moves: Vec<u8>,
    /// Every tag as written, in order.
    pub tags: Vec<Tag>,
    /// Canonical movetext when the game is more than a plain main line.
    pub movetext: Option<String>,
    /// Outcome of the game.
    pub outcome: Outcome,
    /// Content identity used to recognise a repeated game.
    pub fingerprint: u64,
    /// Distinct main-line positions and their next moves.
    pub positions: Vec<StoredPosition>,
}

impl StoredGame {
    /// Canonical result string of the outcome column.
    pub fn result(&self) -> &'static str {
        self.outcome.as_str()
    }

    /// Binary tag blob stored in the `tags` column.
    pub fn tags_blob(&self) -> Vec<u8> {
        encode_tags::encode_tags(&self.tags)
    }
}
