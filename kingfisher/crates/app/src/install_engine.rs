//! Engine catalogue listing and checksum-verified archive downloads.

mod error;
mod parse;
mod port;
mod query;
mod verify;

#[cfg(test)]
mod tests;

use std::sync::Arc;

pub use error::EngineError;
pub use parse::EngineEntry;
pub use port::{ArchiveRequest, ArchiveSink, CatalogueRequest, EngineHttp};
pub use query::{ENGINE_CATALOG_BASE_URL, EngineTarget};
pub use verify::Checksum;

use crate::run_jobs::Cancel;
use verify::HashingSink;

/// Result of a verified archive download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadReceipt {
    /// Number of bytes received.
    pub bytes: u64,
    /// Checksum that was verified against the catalogue entry.
    pub checksum: Checksum,
}

/// Engine catalogue flow with verified streaming downloads.
pub struct EngineCatalogue {
    source: Arc<dyn EngineHttp>,
}

impl EngineCatalogue {
    /// Creates a catalogue flow backed by `source`.
    pub fn new(source: Arc<dyn EngineHttp>) -> Self {
        Self { source }
    }

    /// Lists catalogue entries matching `target`.
    pub async fn list(
        &self,
        target: &EngineTarget,
        cancel: &Cancel,
    ) -> Result<Vec<EngineEntry>, EngineError> {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let request = CatalogueRequest {
            url: target.catalog_url(),
        };
        let body = self.source.fetch_catalogue(request, cancel.clone()).await?;
        parse::parse_catalog(&body, target.os(), target.bmi2())
    }

    /// Downloads `entry` into `sink` and verifies its checksum.
    pub async fn download(
        &self,
        entry: &EngineEntry,
        sink: Arc<dyn ArchiveSink>,
        cancel: &Cancel,
    ) -> Result<DownloadReceipt, EngineError> {
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        if !parse::valid_download_url(&entry.download_url) {
            return Err(EngineError::InvalidDownloadUrl);
        }
        let hashing = Arc::new(HashingSink::new(sink));
        let target: Arc<dyn ArchiveSink> = hashing.clone();
        self.source
            .download_archive(
                ArchiveRequest {
                    url: entry.download_url.clone(),
                },
                cancel.clone(),
                target,
            )
            .await?;
        let (checksum, bytes) = hashing.finish();
        if checksum != entry.checksum {
            return Err(EngineError::ChecksumMismatch {
                expected: entry.checksum,
                actual: checksum,
            });
        }
        Ok(DownloadReceipt { bytes, checksum })
    }
}
