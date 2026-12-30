//! Network adapter for checking GitHub releases.

use futures_util::future::BoxFuture;
use kingfisher_app::check_update::{UpdateError, UpdateHttp, UpdateRequest};
use kingfisher_app::run_jobs::Cancel;

use crate::allow_network::{HttpClient, Request, RequestError};

#[cfg(test)]
mod tests;

/// Release checker transport backed by the shared HTTP client.
pub struct UpdateClient {
    http: HttpClient,
}

impl UpdateClient {
    /// Creates an update client using `http`.
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }
}

impl UpdateHttp for UpdateClient {
    fn fetch(
        &self,
        request: UpdateRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, UpdateError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let outgoing =
                Request::get(request.url).header("Accept", "application/vnd.github+json");
            let response = http
                .send(outgoing, &cancel)
                .await
                .map_err(|error| map_error(&error))?;
            Ok(response.body().to_vec())
        })
    }
}

fn map_error(error: &RequestError) -> UpdateError {
    match error {
        RequestError::NotAllowed => UpdateError::NotAllowed,
        RequestError::Offline => UpdateError::Offline,
        RequestError::TimedOut => UpdateError::TimedOut,
        RequestError::RateLimited { retry_after } => UpdateError::RateLimited {
            retry_after: *retry_after,
        },
        RequestError::Status(status) => UpdateError::Status { status: *status },
        RequestError::TooLarge => UpdateError::TooLarge,
        RequestError::Cancelled => UpdateError::Cancelled,
        RequestError::Malformed => UpdateError::Malformed,
    }
}
