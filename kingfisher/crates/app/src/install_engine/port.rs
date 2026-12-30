//! Ports used by the engine catalogue flow.

use std::sync::Arc;

use futures_util::future::BoxFuture;

use crate::run_jobs::Cancel;

use super::error::EngineError;

/// Receives chunks of a downloaded engine archive.
pub trait ArchiveSink: Send + Sync {
    /// Writes one chunk of the archive.
    fn write(&self, chunk: &[u8]) -> Result<(), EngineError>;
}

/// Request for the engine catalogue list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogueRequest {
    /// Complete HTTPS URL including the OS and BMI2 query.
    pub url: String,
}

/// Request for one archive download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveRequest {
    /// Complete HTTPS URL of the archive.
    pub url: String,
}

/// Network boundary of the engine catalogue flow.
pub trait EngineHttp: Send + Sync {
    /// Fetches the catalogue JSON body.
    fn fetch_catalogue(
        &self,
        request: CatalogueRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, EngineError>>;

    /// Streams an archive into `sink`.
    fn download_archive(
        &self,
        request: ArchiveRequest,
        cancel: Cancel,
        sink: Arc<dyn ArchiveSink>,
    ) -> BoxFuture<'static, Result<(), EngineError>>;
}
