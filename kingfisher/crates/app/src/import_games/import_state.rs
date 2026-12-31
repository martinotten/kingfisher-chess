//! Window-independent state of one database import.

use std::time::{Duration, Instant};

use super::describe_request::{Damage, ImportProgress, ImportRequest, ImportSummary};
use super::error::ImportGamesError;
use super::report_update::ImportUpdate;

/// Everything the import page shows for the active import.
#[derive(Clone, Debug, Default)]
pub struct ImportGamesState {
    request: Option<ImportRequest>,
    progress: ImportProgress,
    damaged: Vec<Damage>,
    summary: Option<ImportSummary>,
    error: Option<ImportGamesError>,
    running: bool,
    generation: u64,
    started: Option<Instant>,
    total_bytes: Option<u64>,
}

impl ImportGamesState {
    /// Creates an idle import state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creation request of the active import.
    pub fn request(&self) -> Option<&ImportRequest> {
        self.request.as_ref()
    }

    /// Latest progress counters.
    pub fn progress(&self) -> ImportProgress {
        self.progress
    }

    /// Damaged games reported so far.
    pub fn damaged(&self) -> &[Damage] {
        &self.damaged
    }

    /// Final summary, when the import finished successfully.
    pub fn summary(&self) -> Option<ImportSummary> {
        self.summary
    }

    /// Last error of the current import.
    pub fn error(&self) -> Option<&ImportGamesError> {
        self.error.as_ref()
    }

    /// Whether the current import is still running.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Current generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// When the current import started, as given by the caller.
    pub fn started(&self) -> Option<Instant> {
        self.started
    }

    /// Total size in bytes of all readable sources, once an import began.
    pub fn total_bytes(&self) -> Option<u64> {
        self.total_bytes
    }

    /// Time elapsed since the current import started.
    pub fn elapsed(&self, now: Instant) -> Duration {
        self.started.map_or(Duration::ZERO, |started| {
            now.saturating_duration_since(started)
        })
    }

    /// Starts a fresh import state at the caller's time `now` with total source bytes.
    pub fn begin(
        &mut self,
        request: ImportRequest,
        now: Instant,
        total_bytes: Option<u64>,
    ) -> (u64, ImportRequest) {
        self.generation = self.generation.wrapping_add(1);
        self.started = Some(now);
        self.total_bytes = total_bytes;
        self.request = Some(request.clone());
        self.progress = ImportProgress::default();
        self.damaged.clear();
        self.summary = None;
        self.error = None;
        self.running = true;
        (self.generation, request)
    }

    /// Applies a job update for `generation`.
    pub fn apply_update(&mut self, generation: u64, update: ImportUpdate) -> bool {
        if generation != self.generation {
            return false;
        }
        match update {
            ImportUpdate::Progress(progress) => self.progress = progress,
            ImportUpdate::Damaged(damage) => {
                if self.damaged.len() < 1_000 {
                    self.damaged.push(damage);
                }
            }
            ImportUpdate::Finished(result) => {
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

    /// Marks a cancelled job as stopped without an error.
    pub fn cancelled(&mut self, generation: u64) -> bool {
        if generation != self.generation {
            return false;
        }
        self.running = false;
        true
    }
}

#[cfg(test)]
#[allow(
    clippy::cognitive_complexity,
    clippy::disallowed_methods,
    reason = "state test covers the update sequence in one place with explicit clock values"
)]
mod tests {
    use super::*;
    use crate::import_games::{DamageKind, ImportPhase};
    use std::path::PathBuf;

    fn request() -> ImportRequest {
        ImportRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            sources: vec![PathBuf::from("/tmp/a.pgn")],
        }
    }

    #[test]
    fn progress_damage_summary_and_stale_updates_are_handled() {
        let mut state = ImportGamesState::new();
        let started = Instant::now();
        let (old, first) = state.begin(request(), started, None);
        assert_eq!(first, request());
        let (new, _) = state.begin(request(), started, None);
        assert_ne!(old, new);
        assert!(!state.apply_update(old, ImportUpdate::Progress(ImportProgress::default())));
        let progress = ImportProgress {
            bytes_read: 12,
            games: 3,
            damaged_games: 1,
            phase: ImportPhase::Reading,
        };
        assert!(state.apply_update(new, ImportUpdate::Progress(progress)));
        assert_eq!(state.progress(), progress);
        assert!(state.is_running());
        let damage = Damage {
            source: PathBuf::from("/tmp/a.pgn"),
            game: 2,
            byte_offset: 10,
            kind: DamageKind::IllegalMove,
        };
        assert!(state.apply_update(new, ImportUpdate::Damaged(damage.clone())));
        assert_eq!(state.damaged(), [damage]);
        let summary = ImportSummary {
            bytes_read: 12,
            games: 3,
            skipped_games: 0,
            damaged_games: 1,
        };
        assert!(state.apply_update(new, ImportUpdate::Finished(Ok(summary))));
        assert_eq!(state.summary(), Some(summary));
        assert!(!state.is_running());
        assert!(state.error().is_none());
    }

    #[test]
    fn cancel_and_failure_end_running_state() {
        let mut state = ImportGamesState::new();
        let (generation, _) = state.begin(request(), Instant::now(), None);
        assert!(state.cancelled(generation));
        assert!(!state.is_running());
        let (generation, _) = state.begin(request(), Instant::now(), None);
        assert!(state.apply_update(
            generation,
            ImportUpdate::Finished(Err(ImportGamesError::Cancelled))
        ));
        assert_eq!(state.error(), Some(&ImportGamesError::Cancelled));
        assert!(!state.is_running());
    }

    #[test]
    fn idle_accessors_real_damage_cap_and_stale_cancel() {
        let mut state = ImportGamesState::new();
        assert!(state.request().is_none());
        assert_eq!(state.progress(), ImportProgress::default());
        assert_eq!(state.generation(), 0);
        assert!(!state.cancelled(9));
        let (generation, _) = state.begin(request(), Instant::now(), None);
        assert_eq!(state.request(), Some(&request()));
        assert_eq!(state.generation(), generation);
        for game in 0..1_001_u64 {
            assert!(state.apply_update(
                generation,
                ImportUpdate::Damaged(Damage {
                    source: PathBuf::from("/tmp/a.pgn"),
                    game,
                    byte_offset: game,
                    kind: DamageKind::IllegalMove,
                })
            ));
        }
        assert_eq!(state.damaged().len(), 1_000);
    }

    #[test]
    fn start_time_and_source_bytes_are_stored_in_the_state() {
        let mut state = ImportGamesState::new();
        let started = Instant::now();
        let (generation, _) = state.begin(request(), started, Some(8));
        assert_eq!(state.generation(), generation);
        assert_eq!(state.started(), Some(started));
        assert_eq!(state.total_bytes(), Some(8));
        assert_eq!(
            state.elapsed(started + Duration::from_secs(2)),
            Duration::from_secs(2)
        );
        let (_, _) = state.begin(request(), started, None);
        assert_eq!(state.total_bytes(), None);
        let idle = ImportGamesState::new();
        assert_eq!(idle.started(), None);
        assert_eq!(idle.total_bytes(), None);
        assert_eq!(idle.elapsed(started), Duration::ZERO);
    }
}
