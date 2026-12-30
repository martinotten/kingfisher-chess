//! Network adapter for engine catalogue listing and archive downloads.

use std::sync::Arc;

use futures_util::future::BoxFuture;

use kingfisher_app::install_engine::{
    ArchiveRequest, ArchiveSink, CatalogueRequest, EngineError, EngineHttp,
};
use kingfisher_app::run_jobs::Cancel;

use crate::allow_network::{HttpClient, Request, RequestError};

#[cfg(test)]
mod tests;

const MAX_CATALOG_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;

/// Engine catalogue transport backed by the shared HTTP client.
pub struct EngineClient {
    http: HttpClient,
}

impl EngineClient {
    /// Creates an engine client using `http`.
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }
}

impl EngineHttp for EngineClient {
    fn fetch_catalogue(
        &self,
        request: CatalogueRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, EngineError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let outgoing = Request::get(request.url)
                .header("Accept", "application/json")
                .max_bytes(MAX_CATALOG_BYTES);
            let response = http
                .send(outgoing, &cancel)
                .await
                .map_err(|error| map_error(&error))?;
            Ok(response.body().to_vec())
        })
    }

    fn download_archive(
        &self,
        request: ArchiveRequest,
        cancel: Cancel,
        sink: Arc<dyn ArchiveSink>,
    ) -> BoxFuture<'static, Result<(), EngineError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let outgoing = Request::get(request.url)
                .header("Accept", "application/octet-stream")
                .max_bytes(MAX_ARCHIVE_BYTES);
            let mut sink_error = None;
            let result = http
                .stream(outgoing, &cancel, &mut |_, chunk| match sink.write(chunk) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        sink_error = Some(error);
                        Err(RequestError::Cancelled)
                    }
                })
                .await;
            if let Some(error) = sink_error {
                return Err(error);
            }
            result.map_err(|error| map_error(&error))
        })
    }
}

fn map_error(error: &RequestError) -> EngineError {
    match error {
        RequestError::NotAllowed => EngineError::NotAllowed,
        RequestError::Offline => EngineError::Offline,
        RequestError::TimedOut => EngineError::TimedOut,
        RequestError::RateLimited { retry_after } => EngineError::RateLimited {
            retry_after: *retry_after,
        },
        RequestError::Status(status) => EngineError::Status { status: *status },
        RequestError::TooLarge => EngineError::TooLarge,
        RequestError::Cancelled => EngineError::Cancelled,
        RequestError::Malformed => EngineError::Malformed,
    }
}
