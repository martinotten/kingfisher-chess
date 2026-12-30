//! Response models and parsing for the opening explorer.

use serde::Deserialize;

use super::error::{Endpoint, ExplorerError};

/// Opening name and ECO code attached to a move or position.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ExplorerOpening {
    /// ECO code.
    #[serde(default)]
    pub eco: String,
    /// Opening name.
    #[serde(default)]
    pub name: String,
}

/// One player in a recent or top game.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct PositionPlayer {
    /// Player name.
    #[serde(default)]
    pub name: String,
    /// Player rating.
    #[serde(default)]
    pub rating: f64,
}

/// A recent or top game shown with a position.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionGame {
    /// UCI move played in the game.
    #[serde(default)]
    pub uci: String,
    /// Lichess game identifier.
    #[serde(default)]
    pub id: String,
    /// Winning side, when the game was decisive.
    #[serde(default)]
    pub winner: Option<String>,
    /// Time control speed.
    #[serde(default)]
    pub speed: String,
    /// Game mode.
    #[serde(default)]
    pub mode: String,
    /// Black player.
    #[serde(default)]
    pub black: PositionPlayer,
    /// White player.
    #[serde(default)]
    pub white: PositionPlayer,
    /// Year of the game.
    #[serde(default)]
    pub year: f64,
    /// Month of the game.
    #[serde(default)]
    pub month: String,
}

/// One candidate move and its statistics.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionMove {
    /// Move in UCI notation.
    #[serde(default)]
    pub uci: String,
    /// Move in SAN notation.
    #[serde(default)]
    pub san: String,
    /// Average rating of the players.
    #[serde(default)]
    pub average_rating: f64,
    /// White wins.
    #[serde(default)]
    pub white: f64,
    /// Black wins.
    #[serde(default)]
    pub black: f64,
    /// Draws.
    #[serde(default)]
    pub draws: f64,
    /// Opening reached by the move.
    #[serde(default)]
    pub opening: Option<ExplorerOpening>,
}

/// The explorer response for one position.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    /// White wins in the position.
    #[serde(default)]
    pub white: f64,
    /// Black wins in the position.
    #[serde(default)]
    pub black: f64,
    /// Draws in the position.
    #[serde(default)]
    pub draws: f64,
    /// Candidate moves.
    #[serde(default)]
    pub moves: Vec<PositionMove>,
    /// Recent games.
    #[serde(default)]
    pub recent_games: Option<Vec<PositionGame>>,
    /// Top games.
    #[serde(default)]
    pub top_games: Option<Vec<PositionGame>>,
    /// Opening of the position.
    #[serde(default)]
    pub opening: Option<ExplorerOpening>,
}

pub(crate) fn parse_position(endpoint: Endpoint, body: &[u8]) -> Result<Position, ExplorerError> {
    serde_json::from_slice(body).map_err(|error| ExplorerError::InvalidResponse {
        endpoint,
        message: error.to_string(),
    })
}
