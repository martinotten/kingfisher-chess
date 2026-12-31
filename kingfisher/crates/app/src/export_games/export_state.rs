//! Window-independent state of one database export.

use super::describe_request::{ExportProgress, ExportRequest, ExportSummary};
use super::error::ExportGamesError;
use super::report_update::ExportUpdate;

/// Everything the export action shows while and after it runs.
#[derive(Clone, Debug, Default)]
pub struct ExportGamesState {
    request: Option<ExportRequest>,
    progress: ExportProgress,
    summary: Option<ExportSummary>,
    error: Option<ExportGamesError>,
    running: bool,
    generation: u64,
}

impl ExportGamesState {
    /// Creates an idle export state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Export request.
    pub fn request(&self) -> Option<&ExportRequest> {
        self.request.as_ref()
    }

    /// Latest progress counters.
    pub fn progress(&self) -> ExportProgress {
        self.progress
    }

    /// Final summary.
    pub fn summary(&self) -> Option<ExportSummary> {
        self.summary
    }

    /// Last error.
    pub fn error(&self) -> Option<&ExportGamesError> {
        self.error.as_ref()
    }

    /// Whether the export is running.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Current generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Starts a fresh export state.
    pub fn begin(&mut self, request: ExportRequest) -> (u64, ExportRequest) {
        self.generation = self.generation.wrapping_add(1);
        self.request = Some(request.clone());
        self.progress = ExportProgress::default();
        self.summary = None;
        self.error = None;
        self.running = true;
        (self.generation, request)
    }

    /// Applies an update for `generation`.
    pub fn apply_update(&mut self, generation: u64, update: ExportUpdate) -> bool {
        if generation != self.generation {
            return false;
        }
        match update {
            ExportUpdate::Progress(progress) => self.progress = progress,
            ExportUpdate::Finished(result) => {
                self.running = false;
                match result {
                    Ok(summary) => {
                        self.summary = Some(summary);
                        self.error = None;
                    }
                    Err(error) => {
                        self.error = Some(error);
                    }
                }
            }
        }
        true
    }

    /// Marks cancellation without setting an error.
    pub fn cancelled(&mut self, generation: u64) -> bool {
        if generation != self.generation {
            return false;
        }
        self.running = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export_games::ExportSelection;
    use std::path::PathBuf;

    fn request() -> ExportRequest {
        ExportRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            target: PathBuf::from("/tmp/a.pgn"),
            selection: ExportSelection::All,
        }
    }

    #[test]
    fn progress_and_summary_ignore_old_generations() {
        let mut state = ExportGamesState::new();
        let (old, _) = state.begin(request());
        let (new, _) = state.begin(request());
        assert!(!state.apply_update(old, ExportUpdate::Finished(Ok(ExportSummary::default()))));
        let progress = ExportProgress {
            games: 2,
            bytes: 100,
        };
        assert!(state.apply_update(new, ExportUpdate::Progress(progress)));
        let summary = ExportSummary {
            games: 2,
            bytes: 100,
        };
        assert!(state.apply_update(new, ExportUpdate::Finished(Ok(summary))));
        assert_eq!(state.summary(), Some(summary));
        assert!(!state.is_running());
    }

    #[test]
    fn cancelling_stops_running_without_error() {
        let mut state = ExportGamesState::new();
        let (generation, _) = state.begin(request());
        assert!(state.cancelled(generation));
        assert!(!state.is_running());
        assert!(state.error().is_none());
        let (generation, _) = state.begin(request());
        assert!(state.apply_update(
            generation,
            ExportUpdate::Finished(Err(ExportGamesError::Cancelled))
        ));
        assert_eq!(state.error(), Some(&ExportGamesError::Cancelled));
    }

    #[test]
    fn idle_request_progress_generation_and_stale_cancel_are_readable() {
        let mut state = ExportGamesState::new();
        assert!(state.request().is_none());
        assert_eq!(state.progress(), ExportProgress::default());
        assert_eq!(state.generation(), 0);
        assert!(!state.cancelled(3));
        let (generation, _) = state.begin(request());
        assert_eq!(state.request(), Some(&request()));
        assert_eq!(state.generation(), generation);
    }
}
