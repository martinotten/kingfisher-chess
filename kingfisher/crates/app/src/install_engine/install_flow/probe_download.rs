//! Download completion, probing, cancellation and cleanup of installed engines.

use super::super::error::EngineError;
use super::describe_download::{
    DownloadOutcome, DownloadPhase, DownloadReport, DownloadStep, DownloadedEngine,
    InstallEngineFlow, InstallFailure, ProbeResult,
};
use crate::allow_network::RequestError;

impl InstallEngineFlow {
    /// Moves a finished archive download to probing or records its failure.
    pub fn finish_download(
        &mut self,
        job: u64,
        result: Result<DownloadedEngine, EngineError>,
    ) -> Option<DownloadStep> {
        let Some(current) = self.download.as_ref().cloned() else {
            return match result {
                Ok(downloaded) => Some(DownloadStep::Discard(downloaded)),
                Err(_) => None,
            };
        };
        if current.id != job || current.phase != DownloadPhase::Downloading {
            return match result {
                Ok(downloaded) => Some(DownloadStep::Discard(downloaded)),
                Err(_) => None,
            };
        }
        match result {
            Ok(downloaded) => {
                let binary = downloaded.binary.clone();
                let active = self.download.as_mut()?;
                active.set_downloaded(downloaded);
                Some(DownloadStep::Probe {
                    job: Box::new(active.clone()),
                    binary,
                    downloaded: Box::new(active.downloaded()?),
                })
            }
            Err(error) => {
                self.download = None;
                let cancelled = matches!(error, EngineError::Request(RequestError::Cancelled));
                let outcome = if cancelled {
                    DownloadOutcome::Cancelled
                } else {
                    DownloadOutcome::Failed(error.clone().into())
                };
                self.report = Some(DownloadReport {
                    entry: current.entry,
                    bytes: current.received,
                    outcome,
                });
                if cancelled {
                    Some(DownloadStep::Cancelled)
                } else {
                    Some(DownloadStep::Failed(error.into()))
                }
            }
        }
    }

    /// Ends a download job whose background job failed.
    pub fn interrupt_download(&mut self, job: u64) -> bool {
        let Some(current) = self.download.take() else {
            return false;
        };
        if current.id != job || current.phase != DownloadPhase::Downloading {
            self.download = Some(current);
            return false;
        }
        self.report = Some(DownloadReport {
            entry: current.entry,
            bytes: current.received,
            outcome: DownloadOutcome::Failed(InstallFailure::Interrupted),
        });
        true
    }

    /// Ends a probe job whose background job failed and returns files to clean.
    pub fn interrupt_probe(&mut self, job: u64) -> Option<DownloadedEngine> {
        let current = self.download.as_ref()?;
        if current.id != job || current.phase != DownloadPhase::Probing {
            return None;
        }
        let current = self.download.take()?;
        let downloaded = current.downloaded();
        self.report = Some(DownloadReport {
            entry: current.entry,
            bytes: current.received,
            outcome: DownloadOutcome::Failed(InstallFailure::Interrupted),
        });
        downloaded
    }

    /// Ends probing an installed engine and adds it to the list on success.
    pub fn finish_probe(
        &mut self,
        job: u64,
        result: Result<crate::run_engine::EngineDescription, crate::run_engine::EngineError>,
    ) -> Option<ProbeResult> {
        let current = self.download.as_ref()?;
        if current.id != job || current.phase != DownloadPhase::Probing {
            return None;
        }
        let current = self.download.take()?;
        let downloaded = current.downloaded();
        match result {
            Ok(description) => self.finish_probe_success(current, downloaded, &description),
            Err(error) => {
                let failure = InstallFailure::Probe(error);
                self.report = Some(DownloadReport {
                    entry: current.entry,
                    bytes: current.received,
                    outcome: DownloadOutcome::Failed(failure.clone()),
                });
                Some(ProbeResult {
                    result: Err(failure),
                    cleanup: downloaded,
                })
            }
        }
    }

    fn finish_probe_success(
        &mut self,
        current: super::describe_download::DownloadJob,
        downloaded: Option<DownloadedEngine>,
        description: &crate::run_engine::EngineDescription,
    ) -> Option<ProbeResult> {
        let downloaded = downloaded?;
        let binary = crate::run_engine::EngineBinary::new(&downloaded.binary);
        let added = if downloaded.cleanup_is_dir() {
            self.engines
                .add_managed(binary, description, downloaded.cleanup_path().to_path_buf())
        } else {
            self.engines.add_described(binary, description)
        };
        match added {
            Ok(engine) => {
                self.report = Some(DownloadReport {
                    entry: current.entry,
                    bytes: downloaded.bytes,
                    outcome: DownloadOutcome::Installed(engine.clone()),
                });
                Some(ProbeResult {
                    result: Ok(engine),
                    cleanup: None,
                })
            }
            Err(error) => {
                let failure = InstallFailure::Install(error);
                self.report = Some(DownloadReport {
                    entry: current.entry,
                    bytes: downloaded.bytes,
                    outcome: DownloadOutcome::Failed(failure.clone()),
                });
                Some(ProbeResult {
                    result: Err(failure),
                    cleanup: Some(downloaded),
                })
            }
        }
    }

    /// Cancels the active download; returns installed files to clean when probing.
    pub fn cancel_download(&mut self) -> Option<DownloadedEngine> {
        let job = self.download.take()?;
        job.cancel.cancel();
        let cleanup = job.downloaded();
        let bytes = cleanup
            .as_ref()
            .map_or(job.received, |download| download.bytes);
        self.report = Some(DownloadReport {
            entry: job.entry,
            bytes,
            outcome: DownloadOutcome::Cancelled,
        });
        cleanup
    }
}
