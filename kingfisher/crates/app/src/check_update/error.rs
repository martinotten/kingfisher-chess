//! Failure of an update check.

use crate::allow_network::RequestError;

/// Why a check for updates failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    /// A repository owner or name was not valid.
    #[error("the repository name is not valid")]
    InvalidRepository,
    /// The current or release version could not be compared.
    #[error("the version `{version}` is not a valid semantic version")]
    InvalidVersion {
        /// Text that failed to parse.
        version: String,
    },
    /// The network request failed.
    #[error(transparent)]
    Request(#[from] RequestError),
    /// The releases response was not a valid JSON list.
    #[error("invalid release response: {message}")]
    InvalidResponse {
        /// Description of the parse failure.
        message: String,
    },
}
