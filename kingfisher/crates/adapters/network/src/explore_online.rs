//! Network adapter for the Lichess opening explorer.

use futures_util::future::BoxFuture;
use kingfisher_app::explore_online::{Endpoint, ExplorerError, ExplorerHttp, ExplorerRequest};
use kingfisher_app::run_jobs::Cancel;

use crate::allow_network::{HttpClient, Request, RequestError};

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
            let endpoint = request.endpoint;
            let mut outgoing = Request::get(request.url).header("Accept", "application/json");
            if let Some(authorization) = request
                .token
                .as_ref()
                .and_then(kingfisher_app::explore_online::ExplorerToken::authorization_header)
            {
                outgoing = outgoing.header("Authorization", authorization);
            }
            let response = http
                .send(outgoing, &cancel)
                .await
                .map_err(|error| map_error(endpoint, &error))?;
            Ok(response.body().to_vec())
        })
    }
}

fn map_error(endpoint: Endpoint, error: &RequestError) -> ExplorerError {
    match error {
        RequestError::NotAllowed => ExplorerError::NotAllowed { endpoint },
        RequestError::Offline => ExplorerError::Offline { endpoint },
        RequestError::TimedOut => ExplorerError::TimedOut { endpoint },
        RequestError::RateLimited { retry_after } => ExplorerError::RateLimited {
            endpoint,
            retry_after: *retry_after,
        },
        RequestError::Status(401) => ExplorerError::Unauthorized { endpoint },
        RequestError::Status(status) => ExplorerError::Status {
            endpoint,
            status: *status,
        },
        RequestError::TooLarge => ExplorerError::TooLarge { endpoint },
        RequestError::Cancelled => ExplorerError::Cancelled,
        RequestError::Malformed => ExplorerError::Malformed { endpoint },
    }
}
