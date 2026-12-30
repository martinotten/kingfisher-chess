//! The network port used by the update checker.

use futures_util::future::BoxFuture;

use crate::run_jobs::Cancel;

use super::error::UpdateError;

/// One releases-list request handed to the network adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateRequest {
    /// Complete GitHub releases API URL.
    pub url: String,
}

/// Transport boundary for update checks.
pub trait UpdateHttp: Send + Sync {
    /// Fetches the releases list body.
    fn fetch(
        &self,
        request: UpdateRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, UpdateError>>;
}
