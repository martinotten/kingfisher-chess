//! Network adapter for the Lichess endgame tablebase.

use futures_util::future::BoxFuture;
use kingfisher_app::probe_tablebase::{TablebaseError, TablebaseHttp, TablebaseRequest};
use kingfisher_app::run_jobs::Cancel;

use crate::allow_network::{HttpClient, Request};

#[cfg(test)]
mod tests;

/// Tablebase transport backed by the shared HTTP client.
pub struct TablebaseClient {
    http: HttpClient,
}

impl TablebaseClient {
    /// Creates a tablebase client using `http`.
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }
}

impl TablebaseHttp for TablebaseClient {
    fn fetch(
        &self,
        request: TablebaseRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, TablebaseError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let outgoing = Request::get(request.url).header("Accept", "application/json");
            let response = http.send(outgoing, &cancel).await?;
            Ok(response.body().to_vec())
        })
    }
}
