//! Network adapters for Lichess and Chess.com accounts.

mod await_callback;
mod call_services;
mod keep_token;

#[cfg(test)]
mod tests;

use std::fmt;

use crate::allow_network::HttpClient;

pub use await_callback::LoopbackServer;
pub use keep_token::{DEFAULT_SERVICE, KeyringVault};

/// Account transport backed by the shared HTTP client.
pub struct ConnectAccountClient {
    http: HttpClient,
}

impl ConnectAccountClient {
    /// Creates an account client using `http`.
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }
}

impl fmt::Debug for ConnectAccountClient {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConnectAccountClient")
            .field("http", &self.http)
            .finish()
    }
}
