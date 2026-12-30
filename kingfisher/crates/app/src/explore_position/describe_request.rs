//! Request and result values of the explore position flow.

use std::path::PathBuf;

use shakmaty::{Chess, Move};

use crate::filter_games::GameFilter;

/// What was played after one position.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PositionStats {
    /// Total games reaching the position under the filter.
    pub total: u64,
    /// Per-next-move statistics, highest game count first.
    pub moves: Vec<MoveStats>,
}

/// Statistics for one next move from the explored position.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveStats {
    /// Legal move played.
    pub chess_move: Move,
    /// Standard algebraic notation of the move.
    pub san: String,
    /// Number of games playing this move.
    pub games: u64,
    /// Games won by White.
    pub white_wins: u64,
    /// Drawn games.
    pub draws: u64,
    /// Games won by Black.
    pub black_wins: u64,
    /// Mean of the known player ratings in these games.
    pub average_rating: Option<f64>,
    /// Latest year among the games, when a date was known.
    pub last_year: Option<u16>,
}

/// Request to explore one position.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplorePositionRequest {
    /// Database to search.
    pub database: PathBuf,
    /// Position to explore.
    pub position: Chess,
    /// Game filter narrowing all statistics.
    pub filter: GameFilter,
}
