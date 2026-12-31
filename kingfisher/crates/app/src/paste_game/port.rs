//! The network port that fetches one game.

use futures_util::future::BoxFuture;

use super::error::PasteError;
use crate::run_jobs::Cancel;

/// One request for a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkRequest {
    /// Complete HTTPS URL.
    pub url: String,
    /// The media type the answer must have.
    pub accept: &'static str,
}

/// Transport boundary for games that a link leads to.
pub trait LinkHttp: Send + Sync {
    /// Fetches the body of the answer.
    fn fetch(
        &self,
        request: LinkRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, PasteError>>;
}
