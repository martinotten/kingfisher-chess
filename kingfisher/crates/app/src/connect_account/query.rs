//! Endpoint URLs and input validation for accounts.

use url::form_urlencoded::Serializer;

use super::error::AccountError;
use super::port::DownloadCursor;

/// Lichess OAuth client id.
pub const LICHESS_CLIENT_ID: &str = "io.github.martinotten.kingfisher-chess";

/// Lichess authorization endpoint.
pub const LICHESS_AUTH_URL: &str = "https://lichess.org/oauth";

/// Lichess token endpoint, also used for revocation.
pub const LICHESS_TOKEN_URL: &str = "https://lichess.org/api/token";

/// Scope requested from Lichess.
pub const LICHESS_SCOPE: &str = "preference:read";

/// Endpoint returning the account of the token owner.
pub const LICHESS_ACCOUNT_URL: &str = "https://lichess.org/api/account";

/// Base URL of Lichess user profiles.
pub const LICHESS_USER_BASE_URL: &str = "https://lichess.org/api/user/";

/// Base URL of the Lichess games export.
pub const LICHESS_GAMES_BASE_URL: &str = "https://lichess.org/api/games/user/";

/// Base URL of Chess.com player statistics.
pub const CHESS_COM_STATS_BASE_URL: &str = "https://api.chess.com/pub/player/";

/// Checks an account name and returns it unchanged.
pub fn validate_username(username: &str) -> Result<&str, AccountError> {
    let valid_length = (1..=64).contains(&username.len());
    let valid_chars = username
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'));
    if !valid_length || !valid_chars || username == "." || username == ".." {
        return Err(AccountError::InvalidUsername);
    }
    Ok(username)
}

/// Returns the Lichess profile URL of a username.
pub fn lichess_user_url(username: &str) -> Result<String, AccountError> {
    Ok(format!(
        "{LICHESS_USER_BASE_URL}{}",
        validate_username(username)?
    ))
}

/// Returns the Chess.com statistics URL of a username.
pub fn chess_com_stats_url(username: &str) -> Result<String, AccountError> {
    let lower = validate_username(username)?.to_ascii_lowercase();
    Ok(format!("{CHESS_COM_STATS_BASE_URL}{lower}/stats"))
}

/// Returns the Chess.com archive listing URL of a username.
pub fn chess_com_archives_url(username: &str) -> Result<String, AccountError> {
    let lower = validate_username(username)?.to_ascii_lowercase();
    Ok(format!("{CHESS_COM_STATS_BASE_URL}{lower}/games/archives"))
}

/// Returns the Lichess games export URL, optionally starting at a cursor.
pub fn lichess_games_url(
    username: &str,
    since: Option<DownloadCursor>,
) -> Result<String, AccountError> {
    let name = validate_username(username)?;
    let mut url = format!(
        "{LICHESS_GAMES_BASE_URL}{name}?perfType=ultraBullet,bullet,blitz,rapid,classical,correspondence&rated=true&sort=dateAsc"
    );
    if let Some(cursor) = since.filter(|cursor| cursor.seconds() != 0) {
        url.push_str(&format!("&since={}", cursor.seconds()));
    }
    Ok(url)
}

/// Builds the Lichess authorization URL with PKCE and a state value.
pub fn authorization_url(
    redirect_uri: &str,
    state: &str,
    challenge: &str,
    username: Option<&str>,
) -> String {
    let mut serializer = Serializer::new(String::new());
    serializer
        .append_pair("response_type", "code")
        .append_pair("client_id", LICHESS_CLIENT_ID)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", LICHESS_SCOPE)
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256");
    if let Some(username) = username {
        serializer.append_pair("username", username);
    }
    format!("{LICHESS_AUTH_URL}?{}", serializer.finish())
}

/// Returns the month encoded in a Chess.com archive URL.
pub fn archive_month(archive: &str) -> Option<(i32, u8)> {
    let url = url::Url::parse(archive).ok()?;
    let mut segments = url.path_segments()?.rev();
    let month = segments.next()?.parse::<u8>().ok()?;
    let year = segments.next()?.parse::<i32>().ok()?;
    (year > 0 && (1..=12).contains(&month)).then_some((year, month))
}
