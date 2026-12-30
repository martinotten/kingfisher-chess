//! Wire formats and ratings of account profiles and game downloads.

use serde::Deserialize;

use super::error::AccountError;
use super::port::{AccessToken, Provider};

/// Ratings by time control.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ratings {
    /// Bullet rating.
    pub bullet: Option<u32>,
    /// Blitz rating.
    pub blitz: Option<u32>,
    /// Rapid rating.
    pub rapid: Option<u32>,
    /// Classical rating.
    pub classical: Option<u32>,
    /// Correspondence or daily rating.
    pub correspondence: Option<u32>,
    /// Puzzle rating.
    pub puzzle: Option<u32>,
}

/// Public profile and ratings of an account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountProfile {
    /// Account username.
    pub username: String,
    /// Optional account title, such as `GM`.
    pub title: Option<String>,
    /// Ratings by time control.
    pub ratings: Ratings,
}

/// One game fetched from an archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadedGame {
    /// PGN text of the game.
    pub pgn: String,
    /// Server time the game ended, in Unix seconds.
    pub end_time: Option<u64>,
}

/// Parses a profile response for `provider`.
pub fn parse_profile(
    provider: Provider,
    body: &[u8],
    requested_username: Option<&str>,
) -> Result<AccountProfile, AccountError> {
    match provider {
        Provider::Lichess => parse_lichess_profile(body, requested_username),
        Provider::ChessCom => parse_chess_com_profile(body, requested_username),
    }
}

#[derive(Deserialize)]
struct RatingWire {
    #[serde(default)]
    rating: Option<u32>,
}

#[derive(Deserialize, Default)]
struct LichessPerfsWire {
    bullet: Option<RatingWire>,
    blitz: Option<RatingWire>,
    rapid: Option<RatingWire>,
    classical: Option<RatingWire>,
    correspondence: Option<RatingWire>,
    puzzle: Option<RatingWire>,
}

#[derive(Deserialize)]
struct LichessWire {
    #[serde(default)]
    username: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    perfs: LichessPerfsWire,
}

fn rating_of(wire: Option<RatingWire>) -> Option<u32> {
    wire.and_then(|entry| entry.rating)
}

fn parse_lichess_profile(
    body: &[u8],
    requested_username: Option<&str>,
) -> Result<AccountProfile, AccountError> {
    let wire: LichessWire = decode(body)?;
    let username = if wire.username.is_empty() {
        requested_username
            .filter(|name| !name.is_empty())
            .ok_or_else(|| invalid("missing username"))?
            .to_owned()
    } else {
        wire.username
    };
    Ok(AccountProfile {
        username,
        title: wire.title.filter(|title| !title.is_empty()),
        ratings: Ratings {
            bullet: rating_of(wire.perfs.bullet),
            blitz: rating_of(wire.perfs.blitz),
            rapid: rating_of(wire.perfs.rapid),
            classical: rating_of(wire.perfs.classical),
            correspondence: rating_of(wire.perfs.correspondence),
            puzzle: rating_of(wire.perfs.puzzle),
        },
    })
}

#[derive(Deserialize)]
struct LastWire {
    #[serde(default)]
    rating: Option<u32>,
}

#[derive(Deserialize)]
struct ChessComPerfWire {
    #[serde(default)]
    last: Option<LastWire>,
}

#[derive(Deserialize, Default)]
struct ChessComStatsWire {
    chess_bullet: Option<ChessComPerfWire>,
    chess_blitz: Option<ChessComPerfWire>,
    chess_rapid: Option<ChessComPerfWire>,
    chess_daily: Option<ChessComPerfWire>,
    puzzle: Option<ChessComPerfWire>,
}

fn chess_com_rating(wire: Option<ChessComPerfWire>) -> Option<u32> {
    wire.and_then(|entry| entry.last)
        .and_then(|last| last.rating)
}

fn parse_chess_com_profile(
    body: &[u8],
    requested_username: Option<&str>,
) -> Result<AccountProfile, AccountError> {
    let wire: ChessComStatsWire = decode(body)?;
    let username = requested_username
        .filter(|name| !name.is_empty())
        .ok_or_else(|| invalid("missing username"))?
        .to_owned();
    Ok(AccountProfile {
        username,
        title: None,
        ratings: Ratings {
            bullet: chess_com_rating(wire.chess_bullet),
            blitz: chess_com_rating(wire.chess_blitz),
            rapid: chess_com_rating(wire.chess_rapid),
            classical: None,
            correspondence: chess_com_rating(wire.chess_daily),
            puzzle: chess_com_rating(wire.puzzle),
        },
    })
}

#[derive(Deserialize)]
struct TokenWire {
    #[serde(default)]
    access_token: Option<String>,
}

/// Parses a token endpoint response.
pub fn parse_access_token(body: &[u8]) -> Result<AccessToken, AccountError> {
    let wire: TokenWire = decode(body)?;
    match wire.access_token {
        Some(token) if !token.is_empty() => Ok(AccessToken::new(token)),
        _ => Err(invalid("missing access token")),
    }
}

#[derive(Deserialize)]
struct ArchivesWire {
    #[serde(default)]
    archives: Vec<String>,
}

/// Parses a Chess.com archive listing.
pub fn parse_archives(body: &[u8]) -> Result<Vec<String>, AccountError> {
    let wire: ArchivesWire = decode(body)?;
    if wire
        .archives
        .iter()
        .any(|archive| !valid_archive_url(archive))
    {
        return Err(invalid("invalid archive URL"));
    }
    Ok(wire.archives)
}

fn valid_archive_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    url.scheme() == "https"
        && url.host_str() == Some("api.chess.com")
        && url.path().starts_with("/pub/player/")
}

#[derive(Deserialize)]
struct ChessComGameWire {
    #[serde(default)]
    pgn: Option<String>,
    #[serde(default)]
    end_time: Option<u64>,
}

#[derive(Deserialize)]
struct ChessComGamesWire {
    #[serde(default)]
    games: Vec<ChessComGameWire>,
}

/// Parses the games in one Chess.com archive.
pub fn parse_chess_com_games(body: &[u8]) -> Result<Vec<DownloadedGame>, AccountError> {
    let wire: ChessComGamesWire = decode(body)?;
    Ok(wire
        .games
        .into_iter()
        .filter_map(|game| {
            let pgn = game.pgn.filter(|text| !text.is_empty())?;
            Some(DownloadedGame {
                pgn,
                end_time: game.end_time,
            })
        })
        .collect())
}

fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, AccountError> {
    serde_json::from_slice(body).map_err(|error| invalid(&error.to_string()))
}

fn invalid(message: &str) -> AccountError {
    AccountError::InvalidResponse {
        message: message.to_owned(),
    }
}
