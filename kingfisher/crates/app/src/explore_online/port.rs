//! The network port used by the opening explorer.

use std::fmt;

use futures_util::future::BoxFuture;

use crate::run_jobs::Cancel;

use super::error::ExplorerError;

/// What a request asks for; it decides how the answer is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endpoint {
    /// Games played on Lichess.
    Lichess,
    /// Lichess games of one player.
    Player,
    /// Games of masters.
    Masters,
    /// One game as PGN text.
    Game,
}

/// A Lichess token that never appears in debug output.
#[derive(Clone, PartialEq, Eq)]
pub struct ExplorerToken(String);

impl ExplorerToken {
    /// Wraps a raw token.
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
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

impl fmt::Debug for ExplorerToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ExplorerToken(<redacted>)")
    }
}

/// One explorer request handed to the network adapter.
#[derive(Clone, Debug)]
pub struct ExplorerRequest {
    /// Endpoint the request goes to.
    pub endpoint: Endpoint,
    /// Complete HTTPS URL including the query.
    pub url: String,
    /// Optional Lichess token; empty tokens are omitted.
    pub token: Option<ExplorerToken>,
}

/// Transport boundary for opening explorer requests.
pub trait ExplorerHttp: Send + Sync {
    /// Fetches the response body for one request.
    fn fetch(
        &self,
        request: ExplorerRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, ExplorerError>>;
}
