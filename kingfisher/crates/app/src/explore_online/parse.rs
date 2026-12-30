//! Response models and parsing for the opening explorer.

use serde::Deserialize;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move};

use super::error::{Endpoint, ExplorerError};

/// Opening name and ECO code attached to a move or position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExplorerOpening {
    /// ECO code.
    pub eco: String,
    /// Opening name.
    pub name: String,
}

/// One player in a recent or top game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PositionPlayer {
    /// Player name.
    pub name: String,
    /// Player rating.
    pub rating: u32,
}

/// A recent or top game shown with a position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionGame {
    /// Move played from the displayed position.
    pub chess_move: Move,
    /// Lichess game identifier.
    pub id: String,
    /// Winning side, when the game was decisive.
    pub winner: Option<String>,
    /// Time control speed.
    pub speed: String,
    /// Game mode.
    pub mode: String,
    /// Black player.
    pub black: PositionPlayer,
    /// White player.
    pub white: PositionPlayer,
    /// Year of the game.
    pub year: u32,
    /// Month of the game.
    pub month: String,
}

/// One candidate move and its statistics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionMove {
    /// Move checked against the displayed position.
    pub chess_move: Move,
    /// Move in SAN notation.
    pub san: String,
    /// Average rating of the players.
    pub average_rating: u32,
    /// White wins.
    pub white: u64,
    /// Black wins.
    pub black: u64,
    /// Draws.
    pub draws: u64,
    /// Opening reached by the move.
    pub opening: Option<ExplorerOpening>,
}

/// The explorer response for one position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Position {
    /// White wins in the position.
    pub white: u64,
    /// Black wins in the position.
    pub black: u64,
    /// Draws in the position.
    pub draws: u64,
    /// Candidate moves.
    pub moves: Vec<PositionMove>,
    /// Recent games.
    pub recent_games: Option<Vec<PositionGame>>,
    /// Top games.
    pub top_games: Option<Vec<PositionGame>>,
    /// Opening of the position.
    pub opening: Option<ExplorerOpening>,
}

#[derive(Deserialize, Default)]
struct OpeningWire {
    #[serde(default)]
    eco: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct PlayerWire {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    rating: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct GameWire {
    #[serde(default)]
    uci: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    winner: Option<String>,
    #[serde(default)]
    speed: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    black: Option<PlayerWire>,
    #[serde(default)]
    white: Option<PlayerWire>,
    #[serde(default)]
    year: Option<u32>,
    #[serde(default)]
    month: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct MoveWire {
    #[serde(default)]
    uci: Option<String>,
    #[serde(default)]
    san: Option<String>,
    #[serde(default)]
    average_rating: Option<u32>,
    #[serde(default)]
    average_opponent_rating: Option<u32>,
    #[serde(default)]
    white: Option<u64>,
    #[serde(default)]
    black: Option<u64>,
    #[serde(default)]
    draws: Option<u64>,
    #[serde(default)]
    opening: Option<OpeningWire>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct PositionWire {
    #[serde(default)]
    white: Option<u64>,
    #[serde(default)]
    black: Option<u64>,
    #[serde(default)]
    draws: Option<u64>,
    #[serde(default)]
    moves: Option<Vec<Option<MoveWire>>>,
    #[serde(default)]
    recent_games: Option<Vec<Option<GameWire>>>,
    #[serde(default)]
    top_games: Option<Vec<Option<GameWire>>>,
    #[serde(default)]
    opening: Option<OpeningWire>,
}

fn wire_opening(wire: OpeningWire) -> ExplorerOpening {
    ExplorerOpening {
        eco: wire.eco.unwrap_or_default(),
        name: wire.name.unwrap_or_default(),
    }
}

fn wire_player(wire: Option<PlayerWire>) -> PositionPlayer {
    let Some(wire) = wire else {
        return PositionPlayer::default();
    };
    PositionPlayer {
        name: wire.name.unwrap_or_default(),
        rating: wire.rating.unwrap_or_default(),
    }
}

fn parse_move(uci: &str, position: &Chess) -> Option<Move> {
    let parsed = UciMove::from_ascii(uci.as_bytes()).ok()?;
    parsed.to_move(position).ok()
}

fn convert_move(wire: MoveWire, position: &Chess) -> Option<PositionMove> {
    let chess_move = parse_move(wire.uci.as_deref()?, position)?;
    let average_rating = wire.average_rating.or(wire.average_opponent_rating);
    Some(PositionMove {
        chess_move,
        san: wire.san.unwrap_or_default(),
        average_rating: average_rating.unwrap_or_default(),
        white: wire.white.unwrap_or_default(),
        black: wire.black.unwrap_or_default(),
        draws: wire.draws.unwrap_or_default(),
        opening: wire.opening.map(wire_opening),
    })
}

fn convert_game(wire: GameWire, position: &Chess) -> Option<PositionGame> {
    let chess_move = parse_move(wire.uci.as_deref()?, position)?;
    Some(PositionGame {
        chess_move,
        id: wire.id.unwrap_or_default(),
        winner: wire.winner,
        speed: wire.speed.unwrap_or_default(),
        mode: wire.mode.unwrap_or_default(),
        black: wire_player(wire.black),
        white: wire_player(wire.white),
        year: wire.year.unwrap_or_default(),
        month: wire.month.unwrap_or_default(),
    })
}

fn convert_games(
    games: Option<Vec<Option<GameWire>>>,
    position: &Chess,
) -> Option<Vec<PositionGame>> {
    let games = games?;
    Some(
        games
            .into_iter()
            .flatten()
            .filter_map(|game| convert_game(game, position))
            .collect(),
    )
}

pub(crate) fn parse_position(
    endpoint: Endpoint,
    body: &[u8],
    position: &Chess,
) -> Result<Position, ExplorerError> {
    let wire: PositionWire =
        serde_json::from_slice(body).map_err(|error| ExplorerError::InvalidResponse {
            endpoint,
            message: error.to_string(),
        })?;
    let moves = wire
        .moves
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter_map(|entry| convert_move(entry, position))
        .collect();
    Ok(Position {
        white: wire.white.unwrap_or_default(),
        black: wire.black.unwrap_or_default(),
        draws: wire.draws.unwrap_or_default(),
        moves,
        recent_games: convert_games(wire.recent_games, position),
        top_games: convert_games(wire.top_games, position),
        opening: wire.opening.map(wire_opening),
    })
}
