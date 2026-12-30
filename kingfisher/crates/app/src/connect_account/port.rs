//! Ports and plain values used by the account flow.

use std::fmt;
use std::sync::Arc;

use futures_util::future::BoxFuture;

use crate::run_jobs::Cancel;

use super::error::AccountError;
use super::parse::AccountProfile;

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
pub trait TokenVault: Send + Sync {
    /// Stores a token and reports whether it was persisted.
    fn save(&self, key: &AccountKey, token: &AccessToken) -> TokenStorage;

    /// Loads a stored token, if any.
    fn load(&self, key: &AccountKey) -> Option<AccessToken>;

    /// Removes a stored token, if any.
    fn delete(&self, key: &AccountKey);
}

/// A PGN chunk target supplied by the caller.
pub trait PgnSink: Send + Sync {
    /// Writes a piece of PGN text or separates games.
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError>;

    /// Records that every game up to `cursor` has been written.
    fn checkpoint(&self, cursor: DownloadCursor) -> Result<(), AccountError>;
}

/// Seconds since the Unix epoch of the last downloaded game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DownloadCursor(u64);

impl DownloadCursor {
    /// Creates a cursor from Unix seconds.
    pub fn new(seconds: u64) -> Self {
        Self(seconds)
    }

    /// Returns the number of seconds since the Unix epoch.
    pub fn seconds(self) -> u64 {
        self.0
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

    /// Waits for the callback and returns its parameters.
    fn wait(
        self: Box<Self>,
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
    ) -> BoxFuture<'static, Result<Vec<super::parse::DownloadedGame>, AccountError>>;

    /// Streams Lichess PGN into `sink`.
    fn stream_lichess_games(
        &self,
        request: LichessGamesRequest,
        cancel: Cancel,
        sink: Arc<dyn PgnSink>,
    ) -> BoxFuture<'static, Result<(), AccountError>>;
}
