//! What the databases page knows about cleaning up.

use std::path::{Path, PathBuf};

use super::error::CleanDatabaseError;
use super::port::CleanReport;
use crate::run_jobs::Cancel;

/// The running or last cleaning. There is at most one at a time.
#[derive(Clone, Debug, Default)]
pub struct CleanDatabaseState {
    running: Option<(PathBuf, Cancel)>,
    result: Option<Result<CleanReport, CleanDatabaseError>>,
}

impl CleanDatabaseState {
    /// Starts cleaning a database, unless one is being cleaned already.
    pub fn begin(&mut self, database: &Path) -> Option<Cancel> {
        if self.is_running() {
            return None;
        }
        let cancel = Cancel::new();
        self.running = Some((database.to_path_buf(), cancel.clone()));
        self.result = None;
        Some(cancel)
    }

    /// Keeps the result. A cancelled cleaning needs no message.
    pub fn finish(&mut self, result: Result<CleanReport, CleanDatabaseError>) {
        self.running = None;
        self.result = (result != Err(CleanDatabaseError::Cancelled)).then_some(result);
    }

    /// Asks the running cleaning to stop. It still has to put its files in order.
    pub fn cancel(&self) {
        if let Some((_, cancel)) = &self.running {
            cancel.cancel();
        }
    }

    /// Forgets the last result.
    pub fn dismiss(&mut self) {
        self.result = None;
    }

    /// Whether a database is being cleaned.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// The database being cleaned.
    pub fn database(&self) -> Option<&Path> {
        self.running.as_ref().map(|(path, _)| path.as_path())
    }

    /// The last result, until it is dismissed.
    pub fn result(&self) -> Option<&Result<CleanReport, CleanDatabaseError>> {
        self.result.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_database_is_cleaned_at_a_time_and_its_result_stays_until_dismissed() {
        let mut state = CleanDatabaseState::default();
        let mine = Path::new("mine.duckdb");
        let cancel = state.begin(mine).expect("started");
        assert_eq!(state.database(), Some(mine));
        assert!(state.begin(Path::new("other.duckdb")).is_none());
        assert_eq!(state.database(), Some(mine));
        assert!(!cancel.is_cancelled());
        let report = CleanReport {
            empty_games: 3,
            bytes_before: 20,
            bytes_after: 10,
        };
        state.finish(Ok(report));
        assert!(!state.is_running());
        assert_eq!(state.result(), Some(&Ok(report)));
        state.dismiss();
        assert_eq!(state.result(), None);
        state.finish(Err(CleanDatabaseError::DiskFull));
        assert!(state.begin(mine).is_some());
        assert_eq!(state.result(), None, "an old failure is over");
    }

    #[test]
    fn a_cancelled_cleaning_runs_until_it_has_ended_and_leaves_no_message() {
        let mut state = CleanDatabaseState::default();
        state.cancel();
        let cancel = state.begin(Path::new("mine.duckdb")).expect("started");
        state.cancel();
        assert!(cancel.is_cancelled() && state.is_running());
        state.finish(Err(CleanDatabaseError::Cancelled));
        assert!(!state.is_running());
        assert_eq!(state.result(), None);
    }
}
