//! Failure of an account operation.

use crate::allow_network::RequestError;

/// Why an account operation failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AccountError {
    /// An account name is empty or contains unsupported characters.
    #[error("the account name is not valid")]
    InvalidUsername,
    /// The server knows nobody with this name.
    #[error("there is no player with this name")]
    UnknownPlayer,
    /// An access token is empty.
    #[error("the access token is empty")]
    InvalidToken,
    /// The network request failed.
    #[error(transparent)]
    Request(#[from] RequestError),
    /// The server rejected the token; sign in again.
    #[error("the account is signed out")]
    SignedOut,
    /// The user denied the OAuth authorization request.
    #[error("the sign-in was denied")]
    Denied,
    /// The OAuth callback could not be bound or read.
    #[error("the sign-in callback is unavailable")]
    CallbackUnavailable,
    /// The OAuth callback carried a different state value.
    #[error("the sign-in response did not match this sign-in attempt")]
    OAuthStateMismatch,
    /// The response was not a valid account document.
    #[error("invalid account response: {message}")]
    InvalidResponse {
        /// Description of the parse failure.
        message: String,
    },
    /// The system key store failed to store, load or delete a token.
    #[error("the system key store failed")]
    KeyStore,
    /// A game chunk could not be written to the sink.
    #[error("the game file could not be written")]
    Storage,
    /// A single game exceeded the maximum buffered game size.
    #[error("a game is too large to buffer")]
    GameTooLarge,
}
