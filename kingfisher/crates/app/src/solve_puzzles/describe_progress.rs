//! Session progress totals and the most recent recorded results.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::describe_puzzle::Puzzle;
use super::describe_session::PuzzleOutcome;

/// Number of recent results kept for the history list.
pub const HISTORY_LIMIT: usize = 50;

/// Aggregate numbers shown for one session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PuzzleProgress {
    /// Puzzles solved, including solved with help.
    pub solved: u64,
    /// Puzzles failed by a wrong move or shown solution.
    pub wrong: u64,
    /// Current consecutive solved puzzles.
    pub streak: u64,
    /// Longest consecutive solved streak.
    pub best_streak: u64,
    /// Total solving time in milliseconds.
    pub total_time_ms: u64,
}

impl PuzzleProgress {
    /// Whether no result has been recorded yet.
    pub fn is_empty(&self) -> bool {
        self.solved == 0 && self.wrong == 0 && self.total_time_ms == 0
    }

    pub(super) fn record(&mut self, outcome: PuzzleOutcome, elapsed: Duration) {
        match outcome {
            PuzzleOutcome::Solved | PuzzleOutcome::SolvedWithHelp => {
                self.solved = self.solved.saturating_add(1);
                self.streak = self.streak.saturating_add(1);
                self.best_streak = self.best_streak.max(self.streak);
            }
            PuzzleOutcome::Failed => {
                self.wrong = self.wrong.saturating_add(1);
                self.streak = 0;
            }
        }
        let millis = u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX);
        self.total_time_ms = self.total_time_ms.saturating_add(millis);
    }
}

/// One stored result of the session history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PuzzleResultRecord {
    /// The puzzle that was answered.
    pub puzzle: Puzzle,
    /// The first recorded result.
    pub outcome: PuzzleOutcome,
    /// Time spent on the puzzle in milliseconds.
    pub elapsed_ms: u64,
}
