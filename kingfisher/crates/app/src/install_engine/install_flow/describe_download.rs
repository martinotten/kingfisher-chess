//! Types describing an engine download, probe and installation result.

use std::path::{Path, PathBuf};

use super::super::error::EngineError;
use super::super::install_engines::{InstalledEngine, InstalledEngineError, InstalledEngines};
use super::super::parse_catalog::EngineEntry;
use crate::remember_choice::SaveInOrder;
use crate::run_engine::EngineError as ProbeError;
use crate::run_jobs::Cancel;

/// Why a download request was not started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DownloadStartError {
    /// Network access is disabled.
    #[error("network access is disabled")]
    NotAllowed,
    /// Another download is already running.
    #[error("another engine download is already running")]
    Busy,
    /// The catalogue has no entry at that index.
    #[error("the catalogue entry is missing")]
    MissingEntry,
}

/// A finished installation that failed in one of its stages.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InstallFailure {
    /// Downloading, verifying or unpacking failed.
    #[error(transparent)]
    Download(#[from] EngineError),
    /// The installed program did not answer as a UCI engine.
    #[error(transparent)]
    Probe(#[from] ProbeError),
    /// The installed engine could not be added to the list.
    #[error(transparent)]
    Install(#[from] InstalledEngineError),
    /// The background job ended without a result.
    #[error("the background engine task failed")]
    Interrupted,
}

/// A downloaded and unpacked engine ready to be probed and listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadedEngine {
    /// Path of the installed engine executable.
    pub binary: PathBuf,
    /// Number of downloaded archive bytes.
    pub bytes: u64,
    cleanup: PathBuf,
    cleanup_dir: bool,
}

impl DownloadedEngine {
    /// Creates a minimal download result whose cleanup removes `binary`.
    pub fn new(binary: PathBuf, bytes: u64) -> Self {
        Self {
            cleanup: binary.clone(),
            cleanup_dir: false,
            binary,
            bytes,
        }
    }

    /// Creates a download result with an explicit installed folder or file to clean.
    pub fn with_cleanup(binary: PathBuf, bytes: u64, cleanup: PathBuf, cleanup_dir: bool) -> Self {
        Self {
            binary,
            bytes,
            cleanup,
            cleanup_dir,
        }
    }

    /// Path to remove when installation fails or is discarded.
    pub fn cleanup_path(&self) -> &Path {
        &self.cleanup
    }

    /// Whether the cleanup path is an installed directory.
    pub fn cleanup_is_dir(&self) -> bool {
        self.cleanup_dir
    }
}

/// Phase of an active engine download job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadPhase {
    /// Downloading and unpacking the catalogue archive.
    Downloading,
    /// The unpacked engine is being probed.
    Probing,
}

/// One running engine download.
#[derive(Clone, Debug)]
pub struct DownloadJob {
    /// Fresh job number.
    pub id: u64,
    /// Catalogue index being downloaded.
    pub index: usize,
    /// Catalogue entry snapshot.
    pub entry: EngineEntry,
    /// Bytes reported by the download so far.
    pub received: u64,
    /// Expected total bytes when the catalogue listed them.
    pub total: Option<u64>,
    /// Current phase.
    pub phase: DownloadPhase,
    /// Cancellation token for this download.
    pub cancel: Cancel,
    downloaded: Option<DownloadedEngine>,
}

impl DownloadJob {
    pub(super) fn new(id: u64, index: usize, entry: EngineEntry) -> Self {
        Self {
            id,
            index,
            total: entry.download_size,
            entry,
            received: 0,
            phase: DownloadPhase::Downloading,
            cancel: Cancel::new(),
            downloaded: None,
        }
    }

    pub(super) fn set_downloaded(&mut self, downloaded: DownloadedEngine) {
        self.downloaded = Some(downloaded);
        self.phase = DownloadPhase::Probing;
    }

    pub(super) fn downloaded(&self) -> Option<DownloadedEngine> {
        self.downloaded.clone()
    }
}

/// Outcome shown after a download ends, is cancelled or fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadOutcome {
    /// The engine was installed and added to the list.
    Installed(InstalledEngine),
    /// The user cancelled the download.
    Cancelled,
    /// The download, probe or installation failed.
    Failed(InstallFailure),
}

/// Final state of the most recent download attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadReport {
    /// Catalogue entry that was downloaded.
    pub entry: EngineEntry,
    /// Bytes received in total.
    pub bytes: u64,
    /// Outcome of the attempt.
    pub outcome: DownloadOutcome,
}

/// What follows a successful download archive step.
#[derive(Clone, Debug)]
pub enum DownloadStep {
    /// The binary exists and must now be probed.
    Probe {
        /// Job number and cancellation token.
        job: DownloadJob,
        /// Installed binary path.
        binary: PathBuf,
        /// Installed files to clean when probing fails.
        downloaded: DownloadedEngine,
    },
    /// Downloading or unpacking failed before probing.
    Failed(InstallFailure),
    /// The download was cancelled.
    Cancelled,
}

/// Result of probing an installed engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeResult {
    /// Installed engine or the failure to add it.
    pub result: Result<InstalledEngine, InstallFailure>,
    /// Installed files to remove when adding failed.
    pub cleanup: Option<DownloadedEngine>,
}

/// Engine page flow state without any window or rendered text.
pub struct InstallEngineFlow {
    pub(super) engines: InstalledEngines,
    pub(super) catalogue: Vec<EngineEntry>,
    pub(super) catalogue_loaded: bool,
    pub(super) catalogue_loading: bool,
    pub(super) catalogue_failure: Option<EngineError>,
    pub(super) catalogue_job: Option<u64>,
    pub(super) catalogue_cancel: Option<Cancel>,
    pub(super) download: Option<DownloadJob>,
    pub(super) report: Option<DownloadReport>,
    pub(super) next_job: u64,
    pub(super) save: SaveInOrder<InstalledEngines>,
}

/// Removes installed files after a failed probe or discarded download.
///
/// # Errors
///
/// Returns a storage error when the files cannot be removed.
pub fn discard_download(download: &DownloadedEngine) -> Result<(), EngineError> {
    let path: &Path = &download.cleanup;
    let result = if download.cleanup_dir {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(EngineError::Storage),
    }
}
