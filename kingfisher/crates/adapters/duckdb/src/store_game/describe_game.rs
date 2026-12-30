//! Plain values of one stored game and its position rows.

use kingfisher_domain::game_tree::{Outcome, Tag};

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

/// Column values needed to reconstruct tags and replay a stored game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredColumns {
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
    /// FEN of a non-standard start position.
    pub start_fen: Option<String>,
    /// Outcome of the game.
    pub outcome: Outcome,
}

/// One game encoded for the `games` table.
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
    /// Encoded tag names in order.
    pub tag_names: Vec<u8>,
    /// Encoded tag values not represented by a column.
    pub tag_values: Vec<u8>,
    /// Canonical movetext when the game is more than a plain main line.
    pub movetext: Option<String>,
    /// Outcome of the game.
    pub outcome: Outcome,
    /// Content identity used to recognise a repeated game.
    pub fingerprint: u64,
}

impl StoredGame {
    /// Canonical result string of the outcome column.
    pub fn result(&self) -> &'static str {
        self.outcome.as_str()
    }

    /// Builds the column view used for tag reconstruction and replay.
    pub fn columns_value(&self) -> StoredColumns {
        StoredColumns {
            white: self.white.clone(),
            white_rating: self.white_rating,
            white_title: self.white_title.clone(),
            black: self.black.clone(),
            black_rating: self.black_rating,
            black_title: self.black_title.clone(),
            event: self.event.clone(),
            site: self.site.clone(),
            round: self.round.clone(),
            date: self.date.clone(),
            date_key: self.date_key,
            time_control: self.time_control.clone(),
            start_fen: self.start_fen.clone(),
            outcome: self.outcome,
        }
    }

    /// Decodes all tags from the stored blobs and columns.
    pub fn tags(&self) -> Result<Vec<Tag>, super::StoreError> {
        super::encode_tags::decode_tag_blobs(
            &self.tag_names,
            &self.tag_values,
            &self.columns_value(),
        )
    }
}

/// One row of the `games` table read back for export or replay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredRow {
    /// Filter columns and outcome.
    pub columns: StoredColumns,
    /// Main-line move bytes.
    pub moves: Vec<u8>,
    /// Encoded tag names in order.
    pub tag_names: Vec<u8>,
    /// Encoded tag values not represented by a column.
    pub tag_values: Vec<u8>,
    /// Canonical movetext when the game is more than a plain main line.
    pub movetext: Option<String>,
}

impl StoredRow {
    /// Decodes all tags from this row.
    pub fn tags(&self) -> Result<Vec<Tag>, super::StoreError> {
        super::encode_tags::decode_tag_blobs(&self.tag_names, &self.tag_values, &self.columns)
    }
}
