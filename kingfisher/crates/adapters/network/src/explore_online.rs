//! Network adapter for the Lichess opening explorer.

use futures_util::future::BoxFuture;
use kingfisher_app::explore_online::{
    Endpoint, ExplorerError, ExplorerHttp, ExplorerRequest, ExplorerToken,
};
use kingfisher_app::run_jobs::Cancel;

use crate::allow_network::{HttpClient, Request};

#[cfg(test)]
mod tests;

/// Explorer transport backed by the shared HTTP client.
pub struct ExplorerClient {
    http: HttpClient,
}

impl ExplorerClient {
    /// Creates an explorer client using `http`.
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }
}

impl ExplorerHttp for ExplorerClient {
    fn fetch(
        &self,
        request: ExplorerRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, ExplorerError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let accept = match request.endpoint {
                Endpoint::Game => "application/x-chess-pgn",
                Endpoint::Lichess | Endpoint::Player | Endpoint::Masters => "application/json",
            };
            let mut outgoing = Request::get(request.url).header("Accept", accept);
            if let Some(authorization) = request
                .token
                .as_ref()
                .and_then(ExplorerToken::authorization_header)
            {
                outgoing = outgoing.header("Authorization", authorization);
            }
            let response = http.send(outgoing, &cancel).await?;
            Ok(response.body().to_vec())
        })
    }
}
