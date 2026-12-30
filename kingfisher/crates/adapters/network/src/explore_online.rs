//! Network adapter for the Lichess opening explorer.

use futures_util::future::BoxFuture;
use kingfisher_app::explore_online::{ExplorerError, ExplorerHttp, ExplorerRequest};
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
            let mut outgoing = Request::get(request.url).header("Accept", "application/json");
            if let Some(authorization) = request
                .token
                .as_ref()
                .and_then(kingfisher_app::explore_online::ExplorerToken::authorization_header)
            {
                outgoing = outgoing.header("Authorization", authorization);
            }
            let response = http.send(outgoing, &cancel).await?;
            Ok(response.body().to_vec())
        })
    }
}
