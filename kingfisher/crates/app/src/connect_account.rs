//! Lichess and Chess.com accounts, sign-in and incremental game downloads.

mod error;
mod fetch;
mod parse;
mod port;
mod query;
mod start;

#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::Arc;

pub use error::AccountError;
pub use parse::{
    AccountProfile, DownloadedGame, Ratings, parse_access_token, parse_archives,
    parse_chess_com_games, parse_profile,
};
pub use port::{
    AccessToken, AccountHttp, AccountKey, ArchiveRequest, ArchivesRequest, CallbackParams,
    DownloadCursor, LichessGamesRequest, LoopbackListener, OAuthCallback, PgnSink, ProfileRequest,
    Provider, RevokeRequest, TokenExchangeRequest, TokenStorage, TokenVault,
};
pub use query::{
    CHESS_COM_STATS_BASE_URL, LICHESS_ACCOUNT_URL, LICHESS_AUTH_URL, LICHESS_CLIENT_ID,
    LICHESS_GAMES_BASE_URL, LICHESS_SCOPE, LICHESS_TOKEN_URL, LICHESS_USER_BASE_URL, archive_month,
    authorization_url, chess_com_archives_url, chess_com_stats_url, lichess_games_url,
    lichess_user_url, validate_username,
};

use crate::run_jobs::Cancel;

/// Public profile of a signed-in account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountSession {
    provider: Provider,
    profile: AccountProfile,
    token: Option<AccessToken>,
    storage: TokenStorage,
}

impl AccountSession {
    /// Returns the account provider.
    pub fn provider(&self) -> Provider {
        self.provider
    }

    /// Returns the public profile and ratings.
    pub fn profile(&self) -> &AccountProfile {
        &self.profile
    }

    /// Returns how the token is kept after sign-in.
    pub fn token_storage(&self) -> TokenStorage {
        self.storage
    }

    /// Returns the session token, if the provider uses one.
    pub fn token(&self) -> Option<&AccessToken> {
        self.token.as_ref()
    }

    /// Creates a session from an already loaded profile.
    pub fn new(
        provider: Provider,
        profile: AccountProfile,
        token: Option<AccessToken>,
        storage: TokenStorage,
    ) -> Self {
        Self {
            provider,
            profile,
            token,
            storage,
        }
    }
}

/// Parameters of an incremental game download.
pub struct DownloadOptions<'a> {
    /// Only games newer than this cursor are requested.
    pub since: Option<DownloadCursor>,
    /// Target receiving the PGN stream.
    pub sink: Arc<dyn PgnSink>,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
}

/// Result of an incremental game download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadReport {
    /// Provider the games came from.
    pub provider: Provider,
    /// Account username.
    pub username: String,
    /// Number of games written to the sink.
    pub games: usize,
    /// Number of PGN bytes written before separators are counted.
    pub bytes: u64,
    /// Cursor to pass as `since` for the next download.
    pub last_game_at: Option<DownloadCursor>,
}

/// A sign-in waiting for the browser callback.
pub struct PendingSignIn {
    start: start::OAuthStart,
    callback: Box<dyn OAuthCallback>,
    http: Arc<dyn AccountHttp>,
    vault: Arc<dyn TokenVault>,
}

impl PendingSignIn {
    /// Returns the authorization URL to open in the browser.
    pub fn auth_url(&self) -> &str {
        &self.start.auth_url
    }

    /// Returns the loopback redirect URI used by the authorization request.
    pub fn redirect_uri(&self) -> &str {
        &self.start.redirect_uri
    }

    /// Waits for the callback, exchanges the code and signs in.
    pub async fn complete(self, cancel: &Cancel) -> Result<AccountSession, AccountError> {
        if cancel.is_cancelled() {
            return Err(AccountError::Cancelled);
        }
        let PendingSignIn {
            start,
            callback,
            http,
            vault,
        } = self;
        let params = callback.wait(cancel.clone()).await?;
        if !start::state_matches(&params.state, &start.state) {
            return Err(AccountError::OAuthStateMismatch);
        }
        if cancel.is_cancelled() {
            return Err(AccountError::Cancelled);
        }
        let exchange = TokenExchangeRequest {
            url: LICHESS_TOKEN_URL.to_owned(),
            client_id: LICHESS_CLIENT_ID.to_owned(),
            code: params.code,
            redirect_uri: start.redirect_uri,
            code_verifier: start.verifier,
        };
        let token = http.exchange_code(exchange, cancel.clone()).await?;
        finish_token_sign_in(http.as_ref(), vault.as_ref(), token, cancel).await
    }
}

impl fmt::Debug for PendingSignIn {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PendingSignIn")
            .field("auth_url", &self.start.auth_url)
            .finish_non_exhaustive()
    }
}

async fn finish_token_sign_in(
    http: &dyn AccountHttp,
    vault: &dyn TokenVault,
    token: AccessToken,
    cancel: &Cancel,
) -> Result<AccountSession, AccountError> {
    if token.is_empty() {
        return Err(AccountError::InvalidToken);
    }
    let request = ProfileRequest {
        provider: Provider::Lichess,
        url: LICHESS_ACCOUNT_URL.to_owned(),
        username: None,
        token: Some(token.clone()),
    };
    let profile = http.fetch_profile(request, cancel.clone()).await?;
    let key = AccountKey::new(Provider::Lichess, profile.username.clone());
    let storage = vault.save(&key, &token);
    Ok(AccountSession::new(
        Provider::Lichess,
        profile,
        Some(token),
        storage,
    ))
}

/// Account flow: sign-in, session lookup, sign-out and game downloads.
pub struct AccountFlow {
    http: Arc<dyn AccountHttp>,
    vault: Arc<dyn TokenVault>,
    loopback: Arc<dyn LoopbackListener>,
}

impl AccountFlow {
    /// Creates an account flow from its network, vault and callback ports.
    pub fn new(
        http: Arc<dyn AccountHttp>,
        vault: Arc<dyn TokenVault>,
        loopback: Arc<dyn LoopbackListener>,
    ) -> Self {
        Self {
            http,
            vault,
            loopback,
        }
    }

    /// Binds the loopback port and prepares a Lichess OAuth sign-in.
    pub fn start_lichess_sign_in(
        &self,
        username: Option<&str>,
    ) -> Result<PendingSignIn, AccountError> {
        let (start, callback) = start::begin(self.loopback.as_ref(), username)?;
        Ok(PendingSignIn {
            start,
            callback,
            http: Arc::clone(&self.http),
            vault: Arc::clone(&self.vault),
        })
    }

    /// Signs in to Lichess with an existing access token.
    pub async fn sign_in_with_token(
        &self,
        token: AccessToken,
        cancel: &Cancel,
    ) -> Result<AccountSession, AccountError> {
        finish_token_sign_in(self.http.as_ref(), self.vault.as_ref(), token, cancel).await
    }

    /// Looks up a Chess.com profile and starts a token-less session.
    pub async fn sign_in_chess_com(
        &self,
        username: &str,
        cancel: &Cancel,
    ) -> Result<AccountSession, AccountError> {
        let url = chess_com_stats_url(username)?;
        let request = ProfileRequest {
            provider: Provider::ChessCom,
            url,
            username: Some(username.to_owned()),
            token: None,
        };
        let profile = self.http.fetch_profile(request, cancel.clone()).await?;
        Ok(AccountSession::new(
            Provider::ChessCom,
            profile,
            None,
            TokenStorage::NotApplicable,
        ))
    }

    /// Loads a stored Lichess token or refreshes a Chess.com profile.
    pub async fn load_session(
        &self,
        provider: Provider,
        username: &str,
        cancel: &Cancel,
    ) -> Result<Option<AccountSession>, AccountError> {
        validate_username(username)?;
        match provider {
            Provider::Lichess => self.load_lichess_session(username, cancel).await,
            Provider::ChessCom => self.sign_in_chess_com(username, cancel).await.map(Some),
        }
    }

    async fn load_lichess_session(
        &self,
        username: &str,
        cancel: &Cancel,
    ) -> Result<Option<AccountSession>, AccountError> {
        let key = AccountKey::new(Provider::Lichess, username);
        let Some(token) = self.vault.load(&key).filter(|token| !token.is_empty()) else {
            return Ok(None);
        };
        let request = ProfileRequest {
            provider: Provider::Lichess,
            url: LICHESS_ACCOUNT_URL.to_owned(),
            username: None,
            token: Some(token.clone()),
        };
        let profile = self.http.fetch_profile(request, cancel.clone()).await?;
        Ok(Some(AccountSession::new(
            Provider::Lichess,
            profile,
            Some(token),
            TokenStorage::Persisted,
        )))
    }

    /// Signs out and revokes the Lichess token when one exists.
    pub async fn sign_out(
        &self,
        session: &AccountSession,
        cancel: &Cancel,
    ) -> Result<(), AccountError> {
        if cancel.is_cancelled() {
            return Err(AccountError::Cancelled);
        }
        let key = AccountKey::new(session.provider, session.profile.username.clone());
        if session.provider == Provider::ChessCom {
            return Ok(());
        }
        let token = session
            .token
            .clone()
            .filter(|token| !token.is_empty())
            .or_else(|| self.vault.load(&key).filter(|token| !token.is_empty()));
        let result = match token {
            Some(token) => {
                self.http
                    .revoke_token(
                        RevokeRequest {
                            url: LICHESS_TOKEN_URL.to_owned(),
                            token,
                        },
                        cancel.clone(),
                    )
                    .await
            }
            None => Ok(()),
        };
        self.vault.delete(&key);
        result
    }

    /// Downloads games newer than `options.since` into `options.sink`.
    pub async fn download_games(
        &self,
        session: &AccountSession,
        options: DownloadOptions<'_>,
    ) -> Result<DownloadReport, AccountError> {
        if options.cancel.is_cancelled() {
            return Err(AccountError::Cancelled);
        }
        validate_username(&session.profile.username)?;
        match session.provider {
            Provider::Lichess => {
                fetch::download_lichess(self.http.as_ref(), session, options).await
            }
            Provider::ChessCom => {
                fetch::download_chess_com(self.http.as_ref(), session, options).await
            }
        }
    }
}

impl fmt::Debug for AccountFlow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccountFlow")
    }
}
