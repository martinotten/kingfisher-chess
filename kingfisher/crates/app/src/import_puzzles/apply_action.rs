//! Applying import tab actions and producing background work.

use std::time::Duration;

use super::describe_request::ImportProgress;
use super::describe_tab::{ImportAction, ImportEffect, ImportTabPhase};
use super::error::ImportPuzzlesError;
use super::report_update::ImportUpdate;
use super::{ImportPuzzlesFlow, validate_request};

impl ImportPuzzlesFlow {
    /// Applies one action and returns the work the owner must start or open.
    pub fn apply(&mut self, action: ImportAction, _now: Duration) -> Vec<ImportEffect> {
        match action {
            ImportAction::Start(request) => self.apply_start(request),
            ImportAction::Update { job, update } => self.apply_update(job, update),
            ImportAction::Cancel => {
                self.cancel();
                Vec::new()
            }
        }
    }

    fn apply_start(&mut self, request: super::ImportRequest) -> Vec<ImportEffect> {
        if let Err(error) = validate_request(&request) {
            self.source = Some(request.source);
            self.target = Some(request.target);
            self.phase = ImportTabPhase::Failed(error);
            self.active_job = None;
            return Vec::new();
        }
        self.prepare_job(request.clone());
        vec![ImportEffect::Start {
            job: self.job,
            request,
        }]
    }

    fn apply_update(&mut self, job: u64, update: ImportUpdate) -> Vec<ImportEffect> {
        if self.active_job != Some(job) {
            return Vec::new();
        }
        match update {
            ImportUpdate::Progress(progress) => {
                self.progress = progress;
                Vec::new()
            }
            ImportUpdate::InvalidLine(line) => {
                self.invalid_lines.push(line);
                Vec::new()
            }
            ImportUpdate::Finished(result) => self.apply_finished(result),
        }
    }

    fn apply_finished(
        &mut self,
        result: Result<super::ImportSummary, ImportPuzzlesError>,
    ) -> Vec<ImportEffect> {
        self.active_job = None;
        match result {
            Ok(summary) => {
                self.progress = ImportProgress {
                    bytes_read: summary.bytes_read,
                    puzzles: summary.puzzles,
                    invalid_lines: summary.invalid_lines,
                };
                self.phase = ImportTabPhase::Succeeded(summary);
                self.target
                    .clone()
                    .map(|path| vec![ImportEffect::OpenDatabase(path)])
                    .unwrap_or_default()
            }
            Err(error) => {
                self.phase = if matches!(error, ImportPuzzlesError::Cancelled) {
                    ImportTabPhase::Cancelled
                } else {
                    ImportTabPhase::Failed(error)
                };
                Vec::new()
            }
        }
    }
}
