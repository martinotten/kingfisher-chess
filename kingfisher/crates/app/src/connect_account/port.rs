//! Ports and plain values used by the account flow.

use std::fmt;
use std::sync::Arc;

use futures_util::future::BoxFuture;

use crate::run_jobs::Cancel;

use super::error::AccountError;
use super::parse_account::AccountProfile;

/// Chess server an account belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    /// Lichess.
    Lichess,
    /// Chess.com.
    ChessCom,
}

impl Provider {
    /// Returns the lower-case provider name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lichess => "lichess",
            Self::ChessCom => "chesscom",
        }
    }
}

/// Identifies one account in the token vault.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AccountKey {
    /// Account provider.
    pub provider: Provider,
    /// Account username.
    pub username: String,
}

impl AccountKey {
    /// Creates a key for an account.
    pub fn new(provider: Provider, username: impl Into<String>) -> Self {
        Self {
            provider,
            username: username.into(),
        }
    }

    /// Returns the key used by credential stores.
    pub fn storage_key(&self) -> String {
        format!("{}:{}", self.provider.as_str(), self.username)
    }
}

/// How a sign-in token is kept after signing in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenStorage {
    /// The token was stored in the system key store.
    Persisted,
    /// No system key store was available; the token lives only in the session.
    SessionOnly,
    /// The provider does not use a token.
    NotApplicable,
}

/// An OAuth access token that never appears in debug output.
#[derive(Clone, PartialEq, Eq)]
pub struct AccessToken(String);

impl AccessToken {
    /// Wraps a raw token.
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    /// Returns the raw token for storage and authorization headers.
    pub fn secret(&self) -> &str {
        &self.0
    }

    /// Returns whether the token is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Returns the value of the `Authorization` header, or `None` when empty.
    pub fn authorization_header(&self) -> Option<String> {
        if self.is_empty() {
            None
        } else {
            Some(format!("Bearer {}", self.0))
        }
    }
}

impl fmt::Debug for AccessToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccessToken(<redacted>)")
    }
}

/// Persists access tokens in the system key store.
///
/// Calls may block on a system dialog, so adapters run them on a blocking pool.
pub trait TokenVault: Send + Sync {
    /// Stores a token and reports whether it was persisted.
    fn save(
        &self,
        key: AccountKey,
        token: AccessToken,
    ) -> BoxFuture<'static, Result<TokenStorage, AccountError>>;

    /// Loads a stored token, if any.
    fn load(
        &self,
        key: AccountKey,
    ) -> BoxFuture<'static, Result<Option<AccessToken>, AccountError>>;

    /// Removes a stored token, if any.
    fn delete(&self, key: AccountKey) -> BoxFuture<'static, Result<(), AccountError>>;
}

/// A PGN chunk target supplied by the caller.
pub trait PgnSink: Send + Sync {
    /// Writes one complete PGN game or its separating text.
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError>;

    /// Records that every game up to `cursor` has been written.
    fn checkpoint(&self, cursor: DownloadCursor) -> Result<(), AccountError>;
}

/// Progress marker of the last downloaded game, in milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadCursor {
    milliseconds: u64,
    game_id: Option<String>,
}

impl DownloadCursor {
    /// Creates a cursor from Unix milliseconds.
    pub fn new(milliseconds: u64) -> Self {
        Self {
            milliseconds,
            game_id: None,
        }
    }

    /// Attaches the identifier of the last game at this cursor.
    pub fn with_game_id(mut self, game_id: impl Into<String>) -> Self {
        self.game_id = Some(game_id.into());
        self
    }

    /// Returns Unix milliseconds since the epoch.
    pub fn milliseconds(&self) -> u64 {
        self.milliseconds
    }

    /// Returns the identifier of the last downloaded game, when known.
    pub fn game_id(&self) -> Option<&str> {
        self.game_id.as_deref()
    }
}

/// Filters for the Lichess games export; default requests all games.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameFilter {
    /// Only rated (`true`) or casual (`false`) games.
    pub rated: Option<bool>,
    /// Only games in these performance categories.
    pub perf_types: Option<Vec<PerfType>>,
}

/// Performance category filter of the Lichess export.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PerfType {
    /// Ultra bullet.
    UltraBullet,
    /// Bullet.
    Bullet,
    /// Blitz.
    Blitz,
    /// Rapid.
    Rapid,
    /// Classical.
    Classical,
    /// Correspondence.
    Correspondence,
}

impl PerfType {
    /// Returns the API spelling of the category.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UltraBullet => "ultraBullet",
            Self::Bullet => "bullet",
            Self::Blitz => "blitz",
            Self::Rapid => "rapid",
            Self::Classical => "classical",
            Self::Correspondence => "correspondence",
        }
    }
}

/// One profile lookup request.
#[derive(Clone, Debug)]
pub struct ProfileRequest {
    /// Provider whose profile is requested.
    pub provider: Provider,
    /// Complete HTTPS URL of the profile.
    pub url: String,
    /// Username used when the response does not repeat it.
    pub username: Option<String>,
    /// Optional authorization token.
    pub token: Option<AccessToken>,
}

/// OAuth authorization-code exchange request.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenExchangeRequest {
    /// Complete HTTPS token endpoint.
    pub url: String,
    /// OAuth client id.
    pub client_id: String,
    /// Authorization code from the callback.
    pub code: String,
    /// Loopback redirect URI used in the authorization request.
    pub redirect_uri: String,
    /// PKCE code verifier.
    pub code_verifier: String,
}

impl fmt::Debug for TokenExchangeRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TokenExchangeRequest")
            .field("url", &self.url)
            .field("client_id", &self.client_id)
            .field("code", &"<redacted>")
            .field("redirect_uri", &self.redirect_uri)
            .field("code_verifier", &"<redacted>")
            .finish()
    }
}

/// Request to revoke an access token.
#[derive(Clone, Debug)]
pub struct RevokeRequest {
    /// Complete HTTPS revocation endpoint.
    pub url: String,
    /// Token to revoke.
    pub token: AccessToken,
}

/// Request for an archive listing.
#[derive(Clone, Debug)]
pub struct ArchivesRequest {
    /// Complete HTTPS URL of the archive list.
    pub url: String,
}

/// Request for the games in one archive.
#[derive(Clone, Debug)]
pub struct ArchiveRequest {
    /// Complete HTTPS URL of the archive.
    pub url: String,
}

/// Request to stream a Lichess user's games.
#[derive(Clone, Debug)]
pub struct LichessGamesRequest {
    /// Complete HTTPS URL including the query filters.
    pub url: String,
    /// Optional authorization token.
    pub token: Option<AccessToken>,
}

/// Translated text shown on the browser callback page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallbackPage {
    /// Text shown when sign-in succeeded.
    pub success: String,
    /// Text shown when sign-in failed or was denied.
    pub failure: String,
}

impl CallbackPage {
    /// Creates callback page texts.
    pub fn new(success: impl Into<String>, failure: impl Into<String>) -> Self {
        Self {
            success: success.into(),
            failure: failure.into(),
        }
    }
}

/// Expected state and page text for one callback wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallbackRequest {
    /// State value generated for this sign-in attempt.
    pub expected_state: String,
    /// Translated text shown in the browser.
    pub page: CallbackPage,
}

/// Values sent by the OAuth loopback callback.
#[derive(Clone, PartialEq, Eq)]
pub struct CallbackParams {
    /// Authorization code.
    pub code: String,
    /// State value echoed from the authorization request.
    pub state: String,
}

impl fmt::Debug for CallbackParams {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CallbackParams")
            .field("code", &"<redacted>")
            .field("state", &self.state)
            .finish()
    }
}

/// One bound loopback callback waiting for the browser.
pub trait OAuthCallback: Send {
    /// Returns the redirect URI pointing at the bound port.
    fn redirect_uri(&self) -> &str;

    /// Waits for the matching callback and returns its parameters.
    fn wait(
        self: Box<Self>,
        request: CallbackRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<CallbackParams, AccountError>>;
}

/// Binds a random loopback port for an OAuth callback.
pub trait LoopbackListener: Send + Sync {
    /// Binds a callback listener on `127.0.0.1`.
    fn bind(&self) -> Result<Box<dyn OAuthCallback>, AccountError>;
}

/// Network boundary of the account flow.
pub trait AccountHttp: Send + Sync {
    /// Fetches and parses a profile.
    fn fetch_profile(
        &self,
        request: ProfileRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<AccountProfile, AccountError>>;

    /// Exchanges an authorization code for an access token.
    fn exchange_code(
        &self,
        request: TokenExchangeRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<AccessToken, AccountError>>;

    /// Revokes an access token.
    fn revoke_token(
        &self,
        request: RevokeRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<(), AccountError>>;

    /// Lists the monthly Chess.com archives of a player.
    fn list_archives(
        &self,
        request: ArchivesRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<String>, AccountError>>;

    /// Fetches the games of one Chess.com archive.
    fn fetch_games(
        &self,
        request: ArchiveRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<super::parse_account::DownloadedGame>, AccountError>>;

    /// Streams Lichess PGN into `sink`.
    fn stream_lichess_games(
        &self,
        request: LichessGamesRequest,
        cancel: Cancel,
        sink: Arc<dyn PgnSink>,
    ) -> BoxFuture<'static, Result<(), AccountError>>;
}
