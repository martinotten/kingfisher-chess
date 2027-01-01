//! The network port used by the search in the rating list.

use futures_util::future::BoxFuture;

use crate::run_jobs::Cancel;

use super::error::FideError;

/// One search handed to the network adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FideRequest {
    /// Complete HTTPS URL including the encoded name.
    pub url: String,
}

/// Transport boundary for the rating list.
pub trait FideHttp: Send + Sync {
    /// Fetches the response body of one search.
    fn fetch(
        &self,
        request: FideRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, FideError>>;
}
