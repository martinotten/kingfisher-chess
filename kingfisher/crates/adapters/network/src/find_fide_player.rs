//! Network adapter for the rating list of FIDE on Lichess.

use futures_util::future::BoxFuture;
use kingfisher_app::find_fide_player::{FideError, FideHttp, FideRequest};
use kingfisher_app::run_jobs::Cancel;

use crate::allow_network::{HttpClient, Request};

#[cfg(test)]
mod tests;

/// Rating list transport backed by the shared HTTP client.
pub struct FideClient {
    http: HttpClient,
}

impl FideClient {
    /// Creates a client of the rating list using `http`.
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }
}

impl FideHttp for FideClient {
    fn fetch(
        &self,
        request: FideRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, FideError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let outgoing = Request::get(request.url).header("Accept", "application/json");
            let response = http.send(outgoing, &cancel).await?;
            Ok(response.body().to_vec())
        })
    }
}
