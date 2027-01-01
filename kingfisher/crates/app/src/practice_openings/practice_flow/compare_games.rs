//! Comparing the repertoire with the games of a database.

use std::sync::Arc;

use shakmaty::Chess;

use super::super::find_gaps::{CoverageReport, PlayedMove};
use super::super::read_repertoire::Repertoire;
use super::PracticeFlow;

/// How far the comparison with the games of a database is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GameComparison {
    /// The gaps come from the repertoire alone.
    #[default]
    None,
    /// The games are being counted.
    Running {
        /// Positions whose games are counted.
        done: usize,
        /// Positions to count in all.
        total: usize,
    },
    /// The gaps include common replies in the games of this database.
    Done {
        /// Name of the database.
        database: String,
    },
}

/// The repertoire to compare on a background thread.
pub struct ComparisonRequest {
    order: u64,
    repertoire: Repertoire,
}

impl ComparisonRequest {
    /// Which comparison this is.
    pub const fn order(&self) -> u64 {
        self.order
    }

    /// How many positions [`ComparisonRequest::run`] asks for.
    pub fn positions(&self) -> usize {
        self.repertoire.count_opponent_positions()
    }

    /// Finds the gaps with what `replies` says was played from a position.
    ///
    /// # Errors
    ///
    /// Returns the first error of `replies`.
    pub fn run<E>(
        &self,
        replies: impl FnMut(&Chess) -> Result<Vec<PlayedMove>, E>,
    ) -> Result<CoverageReport, E> {
        self.repertoire.coverage_in_games(replies)
    }
}

impl PracticeFlow {
    /// Starts to compare the repertoire with games.
    pub fn compare_games(&mut self) -> ComparisonRequest {
        self.last_comparison += 1;
        let request = ComparisonRequest {
            order: self.last_comparison,
            repertoire: self.opened.repertoire.clone(),
        };
        self.view.comparison = GameComparison::Running {
            done: 0,
            total: request.positions(),
        };
        request
    }

    /// Notes that the games of `counted` positions are counted.
    pub fn comparison_goes_on(&mut self, order: u64, counted: usize) {
        if order != self.last_comparison {
            return;
        }
        if let GameComparison::Running { done, .. } = &mut self.view.comparison {
            *done = counted;
        }
    }

    /// Takes in the name of the database and the gaps its games reveal.
    ///
    /// Without them the gaps stay as they were. Returns whether the
    /// comparison `order` was still wanted.
    pub fn finish_comparison(
        &mut self,
        order: u64,
        found: Option<(String, CoverageReport)>,
    ) -> bool {
        let wanted = order == self.last_comparison && self.is_comparing();
        if wanted {
            self.view.comparison = GameComparison::None;
            if let Some((database, report)) = found {
                self.view.gaps = Arc::new(report);
                self.view.comparison = GameComparison::Done { database };
            }
        }
        wanted
    }

    /// Gives up the running comparison.
    pub fn stop_comparison(&mut self) {
        if self.is_comparing() {
            self.view.comparison = GameComparison::None;
        }
    }

    const fn is_comparing(&self) -> bool {
        matches!(self.view.comparison, GameComparison::Running { .. })
    }
}
