//! Network adapters for Lichess and Chess.com accounts.

mod request_account;
mod store_token;
mod wait_callback;

#[cfg(test)]
mod tests;

use std::fmt;

use crate::allow_network::HttpClient;

pub use store_token::{DEFAULT_SERVICE, KeyringVault};
pub use wait_callback::LoopbackServer;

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
