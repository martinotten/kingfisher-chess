//! Tablebase response models and parsing.

use std::cmp::Ordering;

use serde::Deserialize;
use shakmaty::san::SanPlus;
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
}

/// One legal move and what it leads to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablebaseMove {
    /// Move checked against the probed position.
    pub chess_move: Move,
    /// Move in SAN notation.
    pub san: String,
    /// Plies until the next capture or pawn move with best play.
    pub dtz: Option<i64>,
    /// Plies until mate.
    pub dtm: Option<i64>,
    /// Outcome category for the side to move after the move.
    pub category: TablebaseCategory,
}

/// The tablebase answer for one position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TablebaseData {
    /// Plies until mate.
    pub dtm: Option<i64>,
    /// Outcome category for the side to move.
    pub category: TablebaseCategory,
    /// Legal moves: winning ones first, the fastest first; then draws; then losing ones, the
    /// longest resistance first.
    pub moves: Vec<TablebaseMove>,
}

/// How a position ends with best play, seen from one side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    /// This side wins.
    Win,
    /// Nobody wins.
    Draw,
    /// This side loses.
    Loss,
    /// The tablebase cannot tell.
    Unknown,
}

impl TablebaseCategory {
    /// The outcome for the side to move, counting the fifty-move rule.
    fn outcome(self) -> Outcome {
        match self {
            Self::Win | Self::SyzygyWin | Self::MaybeWin => Outcome::Win,
            Self::Loss | Self::SyzygyLoss | Self::MaybeLoss => Outcome::Loss,
            Self::Draw | Self::CursedWin | Self::BlessedLoss => Outcome::Draw,
            Self::Unknown => Outcome::Unknown,
        }
    }
}

impl TablebaseMove {
    /// The outcome for the side that plays this move.
    pub fn outcome(&self) -> Outcome {
        match self.category.outcome() {
            Outcome::Win => Outcome::Loss,
            Outcome::Loss => Outcome::Win,
            other => other,
        }
    }
}

impl TablebaseData {
    /// The outcome for the side to move.
    pub fn outcome(&self) -> Outcome {
        self.category.outcome()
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
    let left_outcome = left.outcome();
    let right_outcome = right.outcome();
    if left_outcome != right_outcome {
        return left_outcome.cmp(&right_outcome);
    }
    match left_outcome {
        Outcome::Win => compare_ascending(move_distance(left), move_distance(right)),
        Outcome::Loss => compare_descending(move_distance(left), move_distance(right)),
        Outcome::Draw | Outcome::Unknown => Ordering::Equal,
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MoveWire {
    uci: Option<String>,
    dtz: Option<i64>,
    dtm: Option<i64>,
    category: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct DataWire {
    dtm: Option<i64>,
    category: Option<String>,
    moves: Option<Vec<Option<MoveWire>>>,
}

fn category_of(wire: Option<&str>) -> TablebaseCategory {
    wire.map(TablebaseCategory::from_wire).unwrap_or_default()
}

fn convert_move(wire: &MoveWire, position: &Chess) -> Option<TablebaseMove> {
    let parsed = UciMove::from_ascii(wire.uci.as_deref()?.as_bytes()).ok()?;
    let chess_move = parsed.to_move(position).ok()?;
    Some(TablebaseMove {
        chess_move,
        san: SanPlus::from_move(position.clone(), chess_move).to_string(),
        dtz: wire.dtz,
        dtm: wire.dtm,
        category: category_of(wire.category.as_deref()),
    })
}

pub(super) fn parse_tablebase(
    body: &[u8],
    position: &Chess,
) -> Result<TablebaseData, TablebaseError> {
    let wire: DataWire =
        serde_json::from_slice(body).map_err(|error| TablebaseError::InvalidResponse {
            message: error.to_string(),
        })?;
    let moves = wire.moves.unwrap_or_default().into_iter().flatten();
    let mut moves: Vec<_> = moves
        .filter_map(|entry| convert_move(&entry, position))
        .collect();
    moves.sort_by(compare_moves);
    Ok(TablebaseData {
        dtm: wire.dtm,
        category: category_of(wire.category.as_deref()),
        moves,
    })
}
