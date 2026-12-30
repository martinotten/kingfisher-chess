//! Engine catalogue listing and checksum-verified archive downloads.

mod build_urls;
mod error;
mod install_archive;
mod install_engines;
mod install_flow;
mod parse_catalog;
mod port;
mod verify_checksum;

#[cfg(test)]
mod tests;

use std::sync::Arc;

pub use build_urls::{ENGINE_CATALOG_BASE_URL, EngineTarget};
pub use error::EngineError;
pub use install_archive::{install_archive, installed_cleanup};
pub use install_engines::{
    INSTALLED_ENGINES_KEY, InstalledEngine, InstalledEngineError, InstalledEngines,
    describe_engine, identify_engine, press_option, stable_engine_id,
};
pub use install_flow::{
    DownloadJob, DownloadOutcome, DownloadPhase, DownloadReport, DownloadStartError, DownloadStep,
    DownloadedEngine, InstallEngineFlow, InstallFailure, ProbeResult, discard_download,
};
pub use parse_catalog::EngineEntry;
pub use port::{ArchiveRequest, ArchiveSink, CatalogueRequest, EngineHttp};
pub use verify_checksum::Checksum;

use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;
use verify_checksum::HashingSink;

/// Whether an archive checksum was verified against the catalogue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verification {
    /// The downloaded bytes matched the catalogue checksum.
    Verified {
        /// Checksum that matched.
        checksum: Checksum,
    },
    /// The catalogue had no checksum; the computed hash is returned for the UI.
    Unverified {
        /// Hash computed from the downloaded bytes.
        computed: Checksum,
    },
}

/// Result of an archive download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadReceipt {
    /// Number of bytes received.
    pub bytes: u64,
    /// Whether the computed hash was verified against the catalogue.
    pub verification: Verification,
}

/// Engine catalogue flow with streaming downloads.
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
            return Err(RequestError::Cancelled.into());
        }
        let request = CatalogueRequest {
            url: target.catalog_url(),
        };
        let body = self.source.fetch_catalogue(request, cancel.clone()).await?;
        parse_catalog::parse_catalog(&body, target.os(), target.bmi2())
    }

    /// Downloads `entry` into `sink`; verifies the checksum when one is listed.
    pub async fn download(
        &self,
        entry: &EngineEntry,
        sink: Arc<dyn ArchiveSink>,
        cancel: &Cancel,
    ) -> Result<DownloadReceipt, EngineError> {
        if cancel.is_cancelled() {
            return Err(RequestError::Cancelled.into());
        }
        if !parse_catalog::valid_download_url(&entry.download_url) {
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
        let (computed, bytes) = hashing.finish();
        let verification = match entry.checksum {
            Some(expected) if computed != expected => {
                return Err(EngineError::ChecksumMismatch {
                    expected,
                    actual: computed,
                });
            }
            Some(expected) => Verification::Verified { checksum: expected },
            None => Verification::Unverified { computed },
        };
        Ok(DownloadReceipt {
            bytes,
            verification,
        })
    }
}
