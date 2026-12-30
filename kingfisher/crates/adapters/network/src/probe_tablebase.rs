//! Network adapter for the Lichess endgame tablebase.

use futures_util::future::BoxFuture;
use kingfisher_app::probe_tablebase::{TablebaseError, TablebaseHttp, TablebaseRequest};
use kingfisher_app::run_jobs::Cancel;

use crate::allow_network::{HttpClient, Request, RequestError};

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
            let response = http
                .send(outgoing, &cancel)
                .await
                .map_err(|error| map_error(&error))?;
            Ok(response.body().to_vec())
        })
    }
}

fn map_error(error: &RequestError) -> TablebaseError {
    match error {
        RequestError::NotAllowed => TablebaseError::NotAllowed,
        RequestError::Offline => TablebaseError::Offline,
        RequestError::TimedOut => TablebaseError::TimedOut,
        RequestError::RateLimited { retry_after } => TablebaseError::RateLimited {
            retry_after: *retry_after,
        },
        RequestError::Status(status) => TablebaseError::Status { status: *status },
        RequestError::TooLarge => TablebaseError::TooLarge,
        RequestError::Cancelled => TablebaseError::Cancelled,
        RequestError::Malformed => TablebaseError::Malformed,
    }
}
