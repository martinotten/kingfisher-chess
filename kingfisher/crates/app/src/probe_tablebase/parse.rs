//! Tablebase response models and parsing.

use serde::Deserialize;

use super::error::TablebaseError;

/// Outcome category reported by the tablebase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TablebaseCategory {
    /// Win for the side to move.
    Win,
    /// Outcome not yet known.
    Unknown,
    /// Maybe a win.
    MaybeWin,
    /// Win under the fifty-move rule.
    CursedWin,
    /// Draw.
    Draw,
    /// Loss under the fifty-move rule.
    BlessedLoss,
    /// Maybe a loss.
    MaybeLoss,
    /// Loss for the side to move.
    Loss,
}

/// One move in a tablebase response.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct TablebaseMove {
    /// Move in UCI notation.
    #[serde(default)]
    pub uci: String,
    /// Move in SAN notation.
    #[serde(default)]
    pub san: String,
    /// Whether the move resets the fifty-move counter.
    #[serde(default)]
    pub zeroing: bool,
    /// Whether the move checkmates.
    #[serde(default)]
    pub checkmate: bool,
    /// Whether the move stalemates.
    #[serde(default)]
    pub stalemate: bool,
    /// Whether the move wins by variant rules.
    #[serde(default)]
    pub variant_win: bool,
    /// Whether the move loses by variant rules.
    #[serde(default)]
    pub variant_loss: bool,
    /// Whether the move leaves insufficient material.
    #[serde(default)]
    pub insufficient_material: bool,
    /// Distance to zeroing move.
    #[serde(default)]
    pub dtz: i64,
    /// Precise distance to zeroing move.
    #[serde(default)]
    pub precise_dtz: i64,
    /// Distance to mate.
    #[serde(default)]
    pub dtm: i64,
    /// Outcome category of the move.
    #[serde(default)]
    pub category: Option<TablebaseCategory>,
}

/// The tablebase answer for one position.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct TablebaseData {
    /// Whether the position is checkmate.
    #[serde(default)]
    pub checkmate: bool,
    /// Whether the position is stalemate.
    #[serde(default)]
    pub stalemate: bool,
    /// Whether the side to move wins by variant rules.
    #[serde(default)]
    pub variant_win: bool,
    /// Whether the side to move loses by variant rules.
    #[serde(default)]
    pub variant_loss: bool,
    /// Whether the position has insufficient material.
    #[serde(default)]
    pub insufficient_material: bool,
    /// Distance to zeroing move.
    #[serde(default)]
    pub dtz: i64,
    /// Precise distance to zeroing move.
    #[serde(default)]
    pub precise_dtz: i64,
    /// Distance to mate.
    #[serde(default)]
    pub dtm: i64,
    /// Outcome category of the position.
    #[serde(default)]
    pub category: Option<TablebaseCategory>,
    /// Legal moves from the position.
    #[serde(default)]
    pub moves: Vec<TablebaseMove>,
}

impl TablebaseData {
    /// Returns the moves ordered losses first, then draws and unknown, then
    /// wins, preserving the server order within each group.
    pub fn sorted_moves(&self) -> Vec<TablebaseMove> {
        let mut moves = self.moves.clone();
        moves.sort_by_key(
            |entry| match entry.category.unwrap_or(TablebaseCategory::Unknown) {
                TablebaseCategory::Loss => 0,
                TablebaseCategory::Win => 2,
                _ => 1,
            },
        );
        moves
    }
}

pub(crate) fn parse_tablebase(body: &[u8]) -> Result<TablebaseData, TablebaseError> {
    serde_json::from_slice(body).map_err(|error| TablebaseError::InvalidResponse {
        message: error.to_string(),
    })
}
