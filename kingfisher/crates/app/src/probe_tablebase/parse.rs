//! Tablebase response models and parsing.

use std::cmp::Ordering;

use serde::Deserialize;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move};

use super::error::TablebaseError;

/// Outcome category reported by the tablebase.
///
/// A position category describes the side to move. A move category describes
/// the side to move after that move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TablebaseCategory {
    /// Win for the side to move.
    Win,
    /// Outcome not yet known.
    #[default]
    Unknown,
    /// Syzygy win with rounded DTZ.
    SyzygyWin,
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
    /// Syzygy loss with rounded DTZ.
    SyzygyLoss,
    /// Loss for the side to move.
    Loss,
}

impl TablebaseCategory {
    /// Maps an API category string; unknown values become [`Self::Unknown`].
    pub fn from_wire(text: &str) -> Self {
        match text {
            "win" => Self::Win,
            "syzygy-win" => Self::SyzygyWin,
            "maybe-win" => Self::MaybeWin,
            "cursed-win" => Self::CursedWin,
            "draw" => Self::Draw,
            "blessed-loss" => Self::BlessedLoss,
            "maybe-loss" => Self::MaybeLoss,
            "syzygy-loss" => Self::SyzygyLoss,
            "loss" => Self::Loss,
            _ => Self::Unknown,
        }
    }

    /// Returns the API spelling of the category.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Win => "win",
            Self::Unknown => "unknown",
            Self::SyzygyWin => "syzygy-win",
            Self::MaybeWin => "maybe-win",
            Self::CursedWin => "cursed-win",
            Self::Draw => "draw",
            Self::BlessedLoss => "blessed-loss",
            Self::MaybeLoss => "maybe-loss",
            Self::SyzygyLoss => "syzygy-loss",
            Self::Loss => "loss",
        }
    }
}

/// One move in a tablebase response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablebaseMove {
    /// Move checked against the probed position.
    pub chess_move: Move,
    /// Move in SAN notation.
    pub san: String,
    /// Whether the move resets the fifty-move counter.
    pub zeroing: bool,
    /// Whether the move converts to a simpler ending.
    pub conversion: bool,
    /// Whether the move checkmates.
    pub checkmate: bool,
    /// Whether the move stalemates.
    pub stalemate: bool,
    /// Whether the move wins by variant rules.
    pub variant_win: bool,
    /// Whether the move loses by variant rules.
    pub variant_loss: bool,
    /// Whether the move leaves insufficient material.
    pub insufficient_material: bool,
    /// Distance to zeroing move.
    pub dtz: Option<i64>,
    /// Precise distance to zeroing move.
    pub precise_dtz: Option<i64>,
    /// Distance to mate.
    pub dtm: Option<i64>,
    /// Distance to conversion.
    pub dtc: Option<i64>,
    /// Distance to win.
    pub dtw: Option<i64>,
    /// Outcome category for the side to move after the move.
    pub category: TablebaseCategory,
}

/// The tablebase answer for one position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TablebaseData {
    /// Whether the position is checkmate.
    pub checkmate: bool,
    /// Whether the position is stalemate.
    pub stalemate: bool,
    /// Whether the side to move wins by variant rules.
    pub variant_win: bool,
    /// Whether the side to move loses by variant rules.
    pub variant_loss: bool,
    /// Whether the position has insufficient material.
    pub insufficient_material: bool,
    /// Distance to zeroing move.
    pub dtz: Option<i64>,
    /// Precise distance to zeroing move.
    pub precise_dtz: Option<i64>,
    /// Distance to mate.
    pub dtm: Option<i64>,
    /// Distance to conversion.
    pub dtc: Option<i64>,
    /// Outcome category for the side to move.
    pub category: TablebaseCategory,
    /// Legal moves from the position.
    pub moves: Vec<TablebaseMove>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MoveOutcome {
    Win,
    Draw,
    Loss,
}

impl TablebaseData {
    /// Returns winning moves first, shortest distance first; then draws; then
    /// losing moves, longest distance first. Ties keep the server order.
    pub fn sorted_moves(&self) -> Vec<TablebaseMove> {
        let mut moves = self.moves.clone();
        moves.sort_by(compare_moves);
        moves
    }
}

fn mover_outcome(category: TablebaseCategory) -> MoveOutcome {
    match category {
        TablebaseCategory::Loss
        | TablebaseCategory::BlessedLoss
        | TablebaseCategory::SyzygyLoss
        | TablebaseCategory::MaybeLoss => MoveOutcome::Win,
        TablebaseCategory::Win
        | TablebaseCategory::CursedWin
        | TablebaseCategory::SyzygyWin
        | TablebaseCategory::MaybeWin => MoveOutcome::Loss,
        TablebaseCategory::Draw | TablebaseCategory::Unknown => MoveOutcome::Draw,
    }
}

fn move_distance(entry: &TablebaseMove) -> Option<u64> {
    entry
        .dtz
        .map(i64::unsigned_abs)
        .or_else(|| entry.dtm.map(i64::unsigned_abs))
}

fn compare_ascending(left: Option<u64>, right: Option<u64>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn compare_descending(left: Option<u64>, right: Option<u64>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => right.cmp(&left),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn compare_moves(left: &TablebaseMove, right: &TablebaseMove) -> Ordering {
    let left_outcome = mover_outcome(left.category);
    let right_outcome = mover_outcome(right.category);
    if left_outcome != right_outcome {
        return (left_outcome as u8).cmp(&(right_outcome as u8));
    }
    match left_outcome {
        MoveOutcome::Win => compare_ascending(move_distance(left), move_distance(right)),
        MoveOutcome::Loss => compare_descending(move_distance(left), move_distance(right)),
        MoveOutcome::Draw => Ordering::Equal,
    }
}

#[derive(Deserialize, Default)]
struct MoveWire {
    #[serde(default)]
    uci: Option<String>,
    #[serde(default)]
    san: Option<String>,
    #[serde(default)]
    zeroing: Option<bool>,
    #[serde(default)]
    conversion: Option<bool>,
    #[serde(default)]
    checkmate: Option<bool>,
    #[serde(default)]
    stalemate: Option<bool>,
    #[serde(default)]
    variant_win: Option<bool>,
    #[serde(default)]
    variant_loss: Option<bool>,
    #[serde(default)]
    insufficient_material: Option<bool>,
    #[serde(default)]
    dtz: Option<i64>,
    #[serde(default)]
    precise_dtz: Option<i64>,
    #[serde(default)]
    dtm: Option<i64>,
    #[serde(default)]
    dtc: Option<i64>,
    #[serde(default)]
    dtw: Option<i64>,
    #[serde(default)]
    category: Option<String>,
}

#[derive(Deserialize, Default)]
struct DataWire {
    #[serde(default)]
    checkmate: Option<bool>,
    #[serde(default)]
    stalemate: Option<bool>,
    #[serde(default)]
    variant_win: Option<bool>,
    #[serde(default)]
    variant_loss: Option<bool>,
    #[serde(default)]
    insufficient_material: Option<bool>,
    #[serde(default)]
    dtz: Option<i64>,
    #[serde(default)]
    precise_dtz: Option<i64>,
    #[serde(default)]
    dtm: Option<i64>,
    #[serde(default)]
    dtc: Option<i64>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    moves: Option<Vec<Option<MoveWire>>>,
}

fn category_of(wire: Option<&str>) -> TablebaseCategory {
    wire.map(TablebaseCategory::from_wire).unwrap_or_default()
}

fn convert_move(wire: MoveWire, position: &Chess) -> Option<TablebaseMove> {
    let parsed = UciMove::from_ascii(wire.uci.as_deref()?.as_bytes()).ok()?;
    let chess_move = parsed.to_move(position).ok()?;
    Some(TablebaseMove {
        chess_move,
        san: wire.san.unwrap_or_default(),
        zeroing: wire.zeroing.unwrap_or_default(),
        conversion: wire.conversion.unwrap_or_default(),
        checkmate: wire.checkmate.unwrap_or_default(),
        stalemate: wire.stalemate.unwrap_or_default(),
        variant_win: wire.variant_win.unwrap_or_default(),
        variant_loss: wire.variant_loss.unwrap_or_default(),
        insufficient_material: wire.insufficient_material.unwrap_or_default(),
        dtz: wire.dtz,
        precise_dtz: wire.precise_dtz,
        dtm: wire.dtm,
        dtc: wire.dtc,
        dtw: wire.dtw,
        category: category_of(wire.category.as_deref()),
    })
}

pub(crate) fn parse_tablebase(
    body: &[u8],
    position: &Chess,
) -> Result<TablebaseData, TablebaseError> {
    let wire: DataWire =
        serde_json::from_slice(body).map_err(|error| TablebaseError::InvalidResponse {
            message: error.to_string(),
        })?;
    let moves = wire
        .moves
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter_map(|entry| convert_move(entry, position))
        .collect();
    Ok(TablebaseData {
        checkmate: wire.checkmate.unwrap_or_default(),
        stalemate: wire.stalemate.unwrap_or_default(),
        variant_win: wire.variant_win.unwrap_or_default(),
        variant_loss: wire.variant_loss.unwrap_or_default(),
        insufficient_material: wire.insufficient_material.unwrap_or_default(),
        dtz: wire.dtz,
        precise_dtz: wire.precise_dtz,
        dtm: wire.dtm,
        dtc: wire.dtc,
        category: category_of(wire.category.as_deref()),
        moves,
    })
}
