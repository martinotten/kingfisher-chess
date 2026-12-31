//! Lichess and Chess.com accounts, sign-in and incremental game downloads.

mod build_urls;
mod count_games;
mod error;
mod fetch_games;
mod parse_account;
mod port;
mod remember_accounts;
mod resume_download;
mod show_accounts;
mod start_sign_in;
mod wait_callback;

#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::Arc;

pub use build_urls::{
    CHESS_COM_STATS_BASE_URL, LICHESS_ACCOUNT_URL, LICHESS_AUTH_URL, LICHESS_CLIENT_ID,
    LICHESS_GAMES_BASE_URL, LICHESS_SCOPE, LICHESS_TOKEN_URL, LICHESS_USER_BASE_URL,
    MIN_LICHESS_SINCE_MS, archive_month, authorization_url, chess_com_archives_url,
    chess_com_stats_url, lichess_games_url, lichess_user_url, validate_username,
};
pub use count_games::{CountedGames, Received};
pub use error::AccountError;
pub use parse_account::{
    AccountProfile, DownloadedGame, Ratings, parse_access_token, parse_archives,
    parse_chess_com_games, parse_profile,
};
pub use port::{
    AccessToken, AccountHttp, AccountKey, ArchiveRequest, ArchivesRequest, DownloadCursor,
    GameFilter, GameInbox, LichessGamesRequest, PerfType, PgnSink, ProfileRequest, Provider,
    RevokeRequest, TokenExchangeRequest, TokenStorage, TokenVault,
};

pub use remember_accounts::{ACCOUNTS_KEY, AccountGames, KnownAccount, KnownAccounts};
pub use show_accounts::{AccountsState, Contact, Download, DownloadPhase, DownloadResult};
pub use wait_callback::{
    CallbackPage, CallbackParams, CallbackRequest, LoopbackListener, OAuthCallback,
};

use crate::allow_network::RequestError;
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

    /// The server and name of the account.
    pub fn key(&self) -> AccountKey {
        AccountKey::new(self.provider, self.profile.username.clone())
    }

    /// A session that sees only what everybody sees.
    pub fn public(provider: Provider, profile: AccountProfile) -> Self {
        Self::new(provider, profile, None, TokenStorage::NotApplicable)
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
    /// Filters for the Lichess games export; the default downloads all games.
    pub filter: GameFilter,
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
    /// Number of PGN bytes written.
    pub bytes: u64,
    /// Cursor to pass as `since` for the next download.
    pub last_game_at: Option<DownloadCursor>,
}

/// A sign-in waiting for the browser callback.
pub struct PendingSignIn {
    start: start_sign_in::OAuthStart,
    page: CallbackPage,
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
            return Err(RequestError::Cancelled.into());
        }
        let PendingSignIn {
            start,
            page,
            callback,
            http,
            vault,
        } = self;
        let request = CallbackRequest {
            expected_state: start.state.clone(),
            page,
        };
        let params = callback.wait(request, cancel.clone()).await?;
        if !start_sign_in::state_matches(&params.state, &start.state) {
            return Err(AccountError::OAuthStateMismatch);
        }
        if cancel.is_cancelled() {
            return Err(RequestError::Cancelled.into());
        }
        let exchange = TokenExchangeRequest {
            url: LICHESS_TOKEN_URL.to_owned(),
            client_id: LICHESS_CLIENT_ID.to_owned(),
            code: params.code,
            redirect_uri: start.redirect_uri,
            code_verifier: start.verifier,
        };
        let token = http
            .exchange_code(exchange, cancel.clone())
            .await
            .map_err(map_signed_out)?;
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

pub(crate) fn map_signed_out(error: AccountError) -> AccountError {
    match error {
        AccountError::Request(RequestError::Status(401)) => AccountError::SignedOut,
        other => other,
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
    let profile = http
        .fetch_profile(request, cancel.clone())
        .await
        .map_err(map_signed_out)?;
    let key = AccountKey::new(Provider::Lichess, profile.username.clone());
    let storage = vault.save(key, token.clone()).await?;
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
        page: CallbackPage,
    ) -> Result<PendingSignIn, AccountError> {
        let (start, callback) = start_sign_in::begin(self.loopback.as_ref(), username)?;
        Ok(PendingSignIn {
            start,
            page,
            callback,
            http: Arc::clone(&self.http),
            vault: Arc::clone(&self.vault),
        })
    }

    /// Finds a player by name; everybody may see the profile.
    pub async fn look_up(
        &self,
        provider: Provider,
        username: &str,
        cancel: &Cancel,
    ) -> Result<AccountSession, AccountError> {
        let url = match provider {
            Provider::Lichess => lichess_user_url(username)?,
            Provider::ChessCom => chess_com_stats_url(username)?,
        };
        let request = ProfileRequest {
            provider,
            url,
            username: Some(username.to_owned()),
            token: None,
        };
        let profile = self.http.fetch_profile(request, cancel.clone()).await;
        let profile = profile.map_err(|error| match error {
            AccountError::Request(RequestError::Status(404)) => AccountError::UnknownPlayer,
            other => other,
        })?;
        Ok(AccountSession::public(provider, profile))
    }

    /// The token the key store holds for `account`.
    pub async fn stored_token(
        &self,
        account: AccountKey,
    ) -> Result<Option<AccessToken>, AccountError> {
        let token = self.vault.load(account).await?;
        Ok(token.filter(|token| !token.is_empty()))
    }

    /// Signs out and revokes the Lichess token when one exists.
    pub async fn sign_out(
        &self,
        session: &AccountSession,
        cancel: &Cancel,
    ) -> Result<(), AccountError> {
        if cancel.is_cancelled() {
            return Err(RequestError::Cancelled.into());
        }
        let key = session.key();
        if session.provider == Provider::ChessCom {
            return Ok(());
        }
        let token = match session.token.clone().filter(|token| !token.is_empty()) {
            Some(token) => Some(token),
            None => self.stored_token(key.clone()).await?,
        };
        let result = match token {
            Some(token) => match self
                .http
                .revoke_token(
                    RevokeRequest {
                        url: LICHESS_TOKEN_URL.to_owned(),
                        token,
                    },
                    cancel.clone(),
                )
                .await
                .map_err(map_signed_out)
            {
                Err(AccountError::SignedOut) => Ok(()),
                other => other,
            },
            None => Ok(()),
        };
        let deleted = self.vault.delete(key).await;
        deleted?;
        result
    }

    /// Downloads games newer than `options.since` into `options.sink`.
    pub async fn download_games(
        &self,
        session: &AccountSession,
        options: DownloadOptions<'_>,
    ) -> Result<DownloadReport, AccountError> {
        if options.cancel.is_cancelled() {
            return Err(RequestError::Cancelled.into());
        }
        validate_username(&session.profile.username)?;
        match session.provider {
            Provider::Lichess => {
                fetch_games::download_lichess(self.http.as_ref(), session, options).await
            }
            Provider::ChessCom => {
                fetch_games::download_chess_com(self.http.as_ref(), session, options).await
            }
        }
    }
}

impl fmt::Debug for AccountFlow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccountFlow")
    }
}
