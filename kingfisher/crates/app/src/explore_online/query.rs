//! URL builders for the opening explorer endpoints.

use shakmaty::fen::Fen;
use shakmaty::{Chess, EnPassantMode};
use url::form_urlencoded::Serializer;

use super::error::Endpoint;
use super::{LichessOptions, MastersOptions};

/// Host of the Lichess opening explorer.
pub const EXPLORER_BASE_URL: &str = "https://explorer.lichess.org";

const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// Selects the Lichess endpoint based on whether a player is named.
pub fn lichess_endpoint(options: &LichessOptions) -> Endpoint {
    match options.player.as_deref() {
        Some(player) if !player.is_empty() => Endpoint::Player,
        _ => Endpoint::Lichess,
    }
}

fn fen_of(position: &Chess) -> String {
    Fen::from_position(position, EnPassantMode::Legal).to_string()
}

/// Builds the URL for a Lichess explorer request.
pub fn lichess_url(position: &Chess, options: &LichessOptions) -> String {
    let mut serializer = Serializer::new(String::new());
    serializer.append_pair("fen", &fen_of(position));
    append_player(&mut serializer, options);
    append_variant(&mut serializer, options);
    append_speeds(&mut serializer, options);
    append_ratings(&mut serializer, options);
    append_month(&mut serializer, "since", options.since);
    append_month(&mut serializer, "until", options.until);
    append_bounded(&mut serializer, "moves", options.moves, MAX_SAFE_INTEGER);
    append_bounded(&mut serializer, "topGames", options.top_games, 4);
    append_bounded(&mut serializer, "recentGames", options.recent_games, 4);
    let endpoint = lichess_endpoint(options).as_str();
    format!("{EXPLORER_BASE_URL}/{endpoint}?{}", serializer.finish())
}

/// Builds the URL for a masters explorer request.
pub fn masters_url(position: &Chess, options: &MastersOptions) -> String {
    let mut serializer = Serializer::new(String::new());
    serializer.append_pair("fen", &fen_of(position));
    append_year(&mut serializer, "since", options.since);
    append_year(&mut serializer, "until", options.until);
    append_bounded(&mut serializer, "moves", options.moves, MAX_SAFE_INTEGER);
    append_bounded(&mut serializer, "topGames", options.top_games, 15);
    format!("{EXPLORER_BASE_URL}/masters?{}", serializer.finish())
}

fn append_player(serializer: &mut Serializer<'_, String>, options: &LichessOptions) {
    let Some(color) = options.color else {
        return;
    };
    let Some(player) = options.player.as_deref().filter(|name| !name.is_empty()) else {
        return;
    };
    serializer.append_pair("player", player);
    serializer.append_pair("color", color.as_str());
}

fn append_variant(serializer: &mut Serializer<'_, String>, options: &LichessOptions) {
    if let Some(variant) = options.variant {
        serializer.append_pair("variant", variant.as_str());
    }
}

fn append_speeds(serializer: &mut Serializer<'_, String>, options: &LichessOptions) {
    let Some(speeds) = options.speeds.as_ref().filter(|list| !list.is_empty()) else {
        return;
    };
    let joined = speeds
        .iter()
        .map(|speed| speed.as_str())
        .collect::<Vec<_>>()
        .join(",");
    serializer.append_pair("speeds", &joined);
}

fn append_ratings(serializer: &mut Serializer<'_, String>, options: &LichessOptions) {
    let Some(ratings) = options.ratings.as_ref().filter(|list| !list.is_empty()) else {
        return;
    };
    let joined = ratings
        .iter()
        .map(|rating| rating.value().to_string())
        .collect::<Vec<_>>()
        .join(",");
    serializer.append_pair("ratings", &joined);
}

fn append_month(
    serializer: &mut Serializer<'_, String>,
    name: &str,
    value: Option<super::YearMonth>,
) {
    if let Some(month) = value {
        serializer.append_pair(name, &month.month_text());
    }
}

fn append_year(
    serializer: &mut Serializer<'_, String>,
    name: &str,
    value: Option<super::YearMonth>,
) {
    if let Some(month) = value {
        serializer.append_pair(name, &month.year_text());
    }
}

fn append_bounded(
    serializer: &mut Serializer<'_, String>,
    name: &str,
    value: Option<u64>,
    max: u64,
) {
    if let Some(value) = value.filter(|value| *value <= max) {
        serializer.append_pair(name, &value.to_string());
    }
}
