//! Addresses of the opening explorer and of single games.

use shakmaty::fen::Fen;
use shakmaty::{Chess, EnPassantMode};
use url::form_urlencoded::Serializer;

use super::error::ExplorerError;
use super::filter_online::{GameSpeed, OnlineFilter, PlayerColor, Rating};
use super::port::Endpoint;
use super::{OnlineQuery, OnlineSource};

/// Host of the Lichess opening explorer.
pub const EXPLORER_BASE_URL: &str = "https://explorer.lichess.org";

/// Host of the games played on Lichess.
const GAME_BASE_URL: &str = "https://lichess.org/game/export";

/// Where a request goes and how its answer is read.
#[derive(Debug)]
pub(super) struct Target {
    pub(super) endpoint: Endpoint,
    pub(super) url: String,
}

type Query<'a> = Serializer<'a, String>;

/// The address that answers `query`.
pub(super) fn position_url(query: &OnlineQuery) -> Result<Target, ExplorerError> {
    let filter = &query.filter;
    filter.check()?;
    let mut serializer = Serializer::new(String::new());
    serializer.append_pair("fen", &fen_of(&query.position));
    let (endpoint, path) = match query.source {
        OnlineSource::Masters => {
            append_years(&mut serializer, filter, ["", ""]);
            (Endpoint::Masters, "masters")
        }
        OnlineSource::Lichess => {
            append_speeds(&mut serializer, &filter.speeds);
            append_years(&mut serializer, filter, ["-01", "-12"]);
            append_players(&mut serializer, filter)
        }
    };
    let url = format!("{EXPLORER_BASE_URL}/{path}?{}", serializer.finish());
    Ok(Target { endpoint, url })
}

/// The address of one game; `id` comes from the server and must not lead elsewhere.
pub(super) fn game_url(source: OnlineSource, id: &str) -> Result<Target, ExplorerError> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(ExplorerError::InvalidResponse {
            message: "a game without a usable name".to_owned(),
        });
    }
    let url = match source {
        OnlineSource::Masters => format!("{EXPLORER_BASE_URL}/masters/pgn/{id}"),
        OnlineSource::Lichess => format!("{GAME_BASE_URL}/{id}"),
    };
    Ok(Target {
        endpoint: Endpoint::Game,
        url,
    })
}

fn fen_of(position: &Chess) -> String {
    Fen::from_position(position, EnPassantMode::Legal).to_string()
}

fn append_speeds(serializer: &mut Query<'_>, speeds: &[GameSpeed]) {
    let names: Vec<_> = speeds.iter().map(|speed| speed.query_value()).collect();
    serializer.append_pair("speeds", &names.join(","));
}

/// Masters are filtered by year, Lichess games by month.
fn append_years(serializer: &mut Query<'_>, filter: &OnlineFilter, months: [&str; 2]) {
    let years = [("since", filter.from_year), ("until", filter.to_year)];
    for ((name, year), month) in years.into_iter().zip(months) {
        if let Some(year) = year {
            serializer.append_pair(name, &format!("{year}{month}"));
        }
    }
}

/// The games of one player are asked for elsewhere and know no rating groups.
fn append_players(serializer: &mut Query<'_>, filter: &OnlineFilter) -> (Endpoint, &'static str) {
    if filter.player.is_empty() {
        let lowest = |rating: &Rating| rating.lowest().to_string();
        let ratings: Vec<_> = filter.ratings.iter().map(lowest).collect();
        serializer.append_pair("ratings", &ratings.join(","));
        return (Endpoint::Lichess, "lichess");
    }
    serializer.append_pair("player", &filter.player);
    let color = match filter.color {
        PlayerColor::White => "white",
        PlayerColor::Black => "black",
    };
    serializer.append_pair("color", color);
    (Endpoint::Player, "player")
}
