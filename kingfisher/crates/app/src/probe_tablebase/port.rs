//! The network port used by the tablebase flow.

use futures_util::future::BoxFuture;

use crate::run_jobs::Cancel;

use super::error::TablebaseError;

/// One tablebase request handed to the network adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablebaseRequest {
    /// Complete HTTPS URL including the encoded FEN.
    pub url: String,
}

/// Transport boundary for tablebase probes.
pub trait TablebaseHttp: Send + Sync {
    /// Fetches the response body for one probe.
    fn fetch(
        &self,
        request: TablebaseRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, TablebaseError>>;
}
