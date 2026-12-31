//! Applying import tab actions and producing background work.

use std::time::Duration;

use super::describe_request::ImportProgress;
use std::sync::Arc;

use super::describe_tab::{INVALID_LINE_LIMIT, ImportAction, ImportEffect, ImportTabPhase};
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
            ImportAction::Reset => self.apply_reset(),
        }
    }

    fn apply_reset(&mut self) -> Vec<ImportEffect> {
        self.slot.cancel();
        self.active_job = None;
        self.source = None;
        self.target = None;
        self.download = None;
        self.phase = ImportTabPhase::Idle;
        self.progress = ImportProgress::default();
        self.invalid_lines = Arc::new(Vec::new());
        self.invalid_line_total = 0;
        Vec::new()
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
            ImportUpdate::Downloading(download) => {
                self.download = Some(download);
                Vec::new()
            }
            ImportUpdate::Progress(mut progress) => {
                self.download = None;
                self.invalid_line_total = self.invalid_line_total.max(progress.invalid_lines);
                progress.invalid_lines = self.invalid_line_total;
                self.progress = progress;
                Vec::new()
            }
            ImportUpdate::InvalidLine(line) => {
                if self.invalid_lines.len() < INVALID_LINE_LIMIT {
                    Arc::make_mut(&mut self.invalid_lines).push(line);
                }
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
        self.download = None;
        match result {
            Ok(summary) => {
                self.invalid_line_total = self.invalid_line_total.max(summary.invalid_lines);
                self.progress = ImportProgress {
                    bytes_read: summary.bytes_read,
                    source_bytes: summary.bytes_read,
                    puzzles: summary.puzzles,
                    invalid_lines: self.invalid_line_total,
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
