//! Reading the answers of the opening explorer.
//!
//! The server leaves fields out or sends `null`, so everything is optional here. Moves are checked
//! against the asked position; one that is not legal there is left out.

use serde::Deserialize;
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Move};

use super::error::ExplorerError;
use super::port::Endpoint;

/// Name of an opening.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ExplorerOpening {
    /// ECO code.
    pub eco: String,
    /// Opening name.
    pub name: String,
}

/// One player of a listed game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PositionPlayer {
    /// Player name.
    pub name: String,
    /// Player rating, when known.
    pub rating: Option<u32>,
}

/// A game listed with a position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionGame {
    /// Name of the game on the server.
    pub id: String,
    /// The move played from the asked position.
    pub san: String,
    /// The side that won; `None` for a draw.
    pub winner: Option<Color>,
    /// White player.
    pub white: PositionPlayer,
    /// Black player.
    pub black: PositionPlayer,
    /// Year of the game, when known.
    pub year: Option<u16>,
}

/// One move played from the position and how its games ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionMove {
    /// The move, legal in the asked position.
    pub chess_move: Move,
    /// The move in SAN notation.
    pub san: String,
    /// Average rating of the players, when known.
    pub average_rating: Option<u32>,
    /// Games won by White.
    pub white: u64,
    /// Drawn games.
    pub draws: u64,
    /// Games won by Black.
    pub black: u64,
}

/// What was played in one position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnlinePosition {
    /// Games won by White.
    pub white: u64,
    /// Drawn games.
    pub draws: u64,
    /// Games won by Black.
    pub black: u64,
    /// The moves played here, the most frequent first.
    pub moves: Vec<PositionMove>,
    /// Notable games, then the newest ones.
    pub games: Vec<PositionGame>,
    /// Opening of the position, when it has a name.
    pub opening: Option<ExplorerOpening>,
}

impl OnlinePosition {
    /// The number of all counted games.
    pub fn total(&self) -> u64 {
        self.white
            .saturating_add(self.draws)
            .saturating_add(self.black)
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct PlayerWire {
    name: Option<String>,
    rating: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct GameWire {
    uci: Option<String>,
    id: Option<String>,
    winner: Option<String>,
    black: Option<PlayerWire>,
    white: Option<PlayerWire>,
    year: Option<u16>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct MoveWire {
    uci: Option<String>,
    average_rating: Option<u32>,
    average_opponent_rating: Option<u32>,
    white: Option<u64>,
    black: Option<u64>,
    draws: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct PositionWire {
    white: Option<u64>,
    black: Option<u64>,
    draws: Option<u64>,
    moves: Option<Vec<Option<MoveWire>>>,
    recent_games: Option<Vec<Option<GameWire>>>,
    top_games: Option<Vec<Option<GameWire>>>,
    opening: Option<ExplorerOpening>,
}

fn read_player(wire: Option<PlayerWire>) -> PositionPlayer {
    let wire = wire.unwrap_or_default();
    PositionPlayer {
        name: wire.name.unwrap_or_default(),
        rating: wire.rating.filter(|rating| *rating > 0),
    }
}

fn read_move(uci: Option<&str>, position: &Chess) -> Option<(Move, String)> {
    let chess_move = UciMove::from_ascii(uci?.as_bytes())
        .ok()?
        .to_move(position)
        .ok()?;
    let san = SanPlus::from_move(position.clone(), chess_move).to_string();
    Some((chess_move, san))
}

fn convert_move(wire: &MoveWire, position: &Chess) -> Option<PositionMove> {
    let (chess_move, san) = read_move(wire.uci.as_deref(), position)?;
    let rating = wire.average_rating.or(wire.average_opponent_rating);
    Some(PositionMove {
        chess_move,
        san,
        average_rating: rating.filter(|rating| *rating > 0),
        white: wire.white.unwrap_or_default(),
        draws: wire.draws.unwrap_or_default(),
        black: wire.black.unwrap_or_default(),
    })
}

fn convert_game(wire: GameWire, position: &Chess) -> Option<PositionGame> {
    let (_, san) = read_move(wire.uci.as_deref(), position)?;
    Some(PositionGame {
        id: wire.id?,
        san,
        winner: match wire.winner.as_deref() {
            Some("white") => Some(Color::White),
            Some("black") => Some(Color::Black),
            _ => None,
        },
        white: read_player(wire.white),
        black: read_player(wire.black),
        year: wire.year,
    })
}

/// The games of a player arrive as one better answer per line while the server counts them.
fn newest_answer(endpoint: Endpoint, body: &[u8]) -> &[u8] {
    if endpoint != Endpoint::Player {
        return body;
    }
    let mut lines = body.split(|byte| *byte == b'\n').rev();
    lines
        .find(|line| !line.trim_ascii().is_empty())
        .unwrap_or(body)
}

pub(super) fn parse_position(
    endpoint: Endpoint,
    body: &[u8],
    position: &Chess,
) -> Result<OnlinePosition, ExplorerError> {
    let wire: PositionWire =
        serde_json::from_slice(newest_answer(endpoint, body)).map_err(|error| {
            ExplorerError::InvalidResponse {
                message: error.to_string(),
            }
        })?;
    let moves = wire.moves.unwrap_or_default().into_iter().flatten();
    let listed = [wire.top_games, wire.recent_games];
    let listed = listed.into_iter().flatten().flatten().flatten();
    let mut games: Vec<PositionGame> = Vec::new();
    for game in listed.filter_map(|game| convert_game(game, position)) {
        // A notable game can be a new one as well.
        if games.iter().all(|known| known.id != game.id) {
            games.push(game);
        }
    }
    Ok(OnlinePosition {
        white: wire.white.unwrap_or_default(),
        draws: wire.draws.unwrap_or_default(),
        black: wire.black.unwrap_or_default(),
        moves: moves
            .filter_map(|entry| convert_move(&entry, position))
            .collect(),
        games,
        opening: wire.opening.filter(|opening| !opening.name.is_empty()),
    })
}
