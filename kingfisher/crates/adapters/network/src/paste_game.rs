//! Network adapter that fetches the game behind a link.

use futures_util::future::BoxFuture;
use kingfisher_app::paste_game::{LinkHttp, LinkRequest, PasteError};
use kingfisher_app::run_jobs::Cancel;

use crate::allow_network::{HttpClient, Request};

#[cfg(test)]
mod tests;

/// Transport for linked games backed by the shared HTTP client.
pub struct LinkClient {
    http: HttpClient,
}

impl LinkClient {
    /// Creates a client using `http`.
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }
}

impl LinkHttp for LinkClient {
    fn fetch(
        &self,
        request: LinkRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, PasteError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let outgoing = Request::get(request.url).header("Accept", request.accept);
            let response = http.send(outgoing, &cancel).await?;
            Ok(response.body().to_vec())
        })
    }
}
