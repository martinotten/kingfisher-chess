//! Engine page flow state: catalogue, downloads, probes and ordered persistence.

mod describe_download;
mod probe_download;
mod save_engines;
#[cfg(test)]
mod tests;

pub use describe_download::{
    DownloadJob, DownloadOutcome, DownloadPhase, DownloadReport, DownloadStartError, DownloadStep,
    DownloadedEngine, InstallEngineFlow, InstallFailure, ProbeResult, discard_download,
};

use super::error::EngineError;
use super::parse_catalog::EngineEntry;
use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

impl InstallEngineFlow {
    /// Creates flow state around an installed engine list.
    pub fn new(engines: super::install_engines::InstalledEngines) -> Self {
        Self {
            engines,
            catalogue: Vec::new(),
            catalogue_loaded: false,
            catalogue_loading: false,
            catalogue_failure: None,
            catalogue_job: None,
            catalogue_cancel: None,
            download: None,
            report: None,
            next_job: 0,
            save: crate::remember_choice::SaveInOrder::new(),
        }
    }

    /// Replaces the list after restoring it from storage.
    pub fn replace_engines(&mut self, engines: super::install_engines::InstalledEngines) {
        self.engines = engines;
    }

    /// Installed engines in display order.
    pub fn engines(&self) -> &super::install_engines::InstalledEngines {
        &self.engines
    }

    /// Mutable access to the installed list.
    pub fn engines_mut(&mut self) -> &mut super::install_engines::InstalledEngines {
        &mut self.engines
    }

    /// Current catalogue entries.
    pub fn catalogue(&self) -> &[EngineEntry] {
        &self.catalogue
    }

    /// Whether the catalogue was requested at least once.
    pub fn catalogue_loaded(&self) -> bool {
        self.catalogue_loaded
    }

    /// Whether a catalogue request is running.
    pub fn catalogue_loading(&self) -> bool {
        self.catalogue_loading
    }

    /// Failure of the latest catalogue request.
    pub fn catalogue_failure(&self) -> Option<&EngineError> {
        self.catalogue_failure.as_ref()
    }

    /// The active download, if any.
    pub fn download(&self) -> Option<&DownloadJob> {
        self.download.as_ref()
    }

    /// The latest finished or cancelled download.
    pub fn report(&self) -> Option<&DownloadReport> {
        self.report.as_ref()
    }

    pub(super) fn next_job(&mut self) -> u64 {
        self.next_job = self.next_job.saturating_add(1);
        self.next_job
    }

    /// Starts a catalogue request, cancelling any older request.
    ///
    /// # Errors
    ///
    /// Returns [`EngineError::Request(RequestError::NotAllowed)`] without permission.
    pub fn start_catalogue(&mut self, allowed: bool) -> Result<(u64, Cancel), EngineError> {
        if !allowed {
            return Err(EngineError::Request(RequestError::NotAllowed));
        }
        if let Some(old) = self.catalogue_cancel.take() {
            old.cancel();
        }
        let id = self.next_job();
        let cancel = Cancel::new();
        self.catalogue_job = Some(id);
        self.catalogue_cancel = Some(cancel.clone());
        self.catalogue_loading = true;
        self.catalogue_loaded = true;
        self.catalogue_failure = None;
        Ok((id, cancel))
    }

    /// Cancels the running catalogue request; stale results are ignored.
    pub fn cancel_catalogue(&mut self) -> bool {
        let Some(cancel) = self.catalogue_cancel.take() else {
            return false;
        };
        cancel.cancel();
        self.catalogue_job = None;
        self.catalogue_loading = false;
        true
    }

    /// Whether `job` is the current catalogue request.
    pub fn is_current_catalogue(&self, job: u64) -> bool {
        self.catalogue_job == Some(job)
    }

    /// Ends a catalogue request whose background job failed.
    pub fn abandon_catalogue(&mut self, job: u64) -> bool {
        if self.catalogue_job != Some(job) {
            return false;
        }
        self.catalogue_job = None;
        self.catalogue_cancel = None;
        self.catalogue_loading = false;
        self.catalogue_failure = Some(EngineError::Interrupted);
        true
    }

    /// Accepts the result of a catalogue request when it is still current.
    pub fn finish_catalogue(
        &mut self,
        job: u64,
        result: Result<Vec<EngineEntry>, EngineError>,
    ) -> Option<Result<Vec<EngineEntry>, EngineError>> {
        if self.catalogue_job != Some(job) {
            return None;
        }
        self.catalogue_job = None;
        self.catalogue_cancel = None;
        self.catalogue_loading = false;
        match &result {
            Ok(entries) => {
                self.catalogue = entries.clone();
                self.catalogue_failure = None;
            }
            Err(EngineError::Request(RequestError::Cancelled)) => {}
            Err(error) => self.catalogue_failure = Some(error.clone()),
        }
        Some(result)
    }

    /// Starts downloading `index` when network is allowed and nothing is running.
    ///
    /// # Errors
    ///
    /// Returns why the download cannot start.
    pub fn start_download(
        &mut self,
        allowed: bool,
        index: usize,
    ) -> Result<DownloadJob, DownloadStartError> {
        if !allowed {
            return Err(DownloadStartError::NotAllowed);
        }
        if self.download.is_some() {
            return Err(DownloadStartError::Busy);
        }
        let entry = self
            .catalogue
            .get(index)
            .cloned()
            .ok_or(DownloadStartError::MissingEntry)?;
        let id = self.next_job();
        let job = DownloadJob::new(id, index, entry);
        self.download = Some(job.clone());
        self.report = None;
        Ok(job)
    }

    /// Updates byte progress of the current download job.
    pub fn report_progress(&mut self, job: u64, received: u64) -> bool {
        let Some(current) = self.download.as_mut() else {
            return false;
        };
        if current.id != job
            || current.phase != DownloadPhase::Downloading
            || current.received == received
        {
            return false;
        }
        current.received = received;
        true
    }

    /// Cancels catalogue and download work when network permission is withdrawn.
    pub fn cancel_for_permission(&mut self) -> Option<DownloadedEngine> {
        self.cancel_catalogue();
        self.cancel_download()
    }
}
