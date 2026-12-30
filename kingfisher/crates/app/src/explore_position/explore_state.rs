//! Window-independent state of the position explorer view.

use super::describe_request::{ExplorePositionRequest, PositionStats};
use super::error::ExplorePositionError;
use kingfisher_domain::game_tree::Outcome;

/// Stable id of a database game shown by the explorer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExploreGameId(pub u64);

/// One game below the explored position.
#[derive(Clone, Debug, PartialEq)]
pub struct ExploreGame {
    /// Game id.
    pub id: ExploreGameId,
    /// White player.
    pub white: Option<String>,
    /// White Elo.
    pub white_rating: Option<i32>,
    /// Black player.
    pub black: Option<String>,
    /// Black Elo.
    pub black_rating: Option<i32>,
    /// Date text.
    pub date: Option<String>,
    /// Result.
    pub result: Outcome,
    /// Plies of the game.
    pub ply_count: u32,
    /// First ply where the position appeared.
    pub matched_ply: Option<u32>,
}

/// Everything the position explorer shows for one board position.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExplorePositionState {
    request: Option<ExplorePositionRequest>,
    stats: Option<PositionStats>,
    previous: Option<PositionStats>,
    games: Vec<ExploreGame>,
    error: Option<ExplorePositionError>,
    running: bool,
    stale: bool,
    generation: u64,
}

impl ExplorePositionState {
    /// Creates an empty explorer state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Current request, if a position was explored.
    pub fn request(&self) -> Option<&ExplorePositionRequest> {
        self.request.as_ref()
    }

    /// Current statistics when they belong to the shown position.
    pub fn stats(&self) -> Option<&PositionStats> {
        self.stats.as_ref()
    }

    /// Old statistics shown dimmed while a new position is loading.
    pub fn previous(&self) -> Option<&PositionStats> {
        self.previous.as_ref()
    }

    /// Statistics to draw: current when fresh, old numbers dimmed while stale.
    pub fn visible_stats(&self) -> Option<&PositionStats> {
        if self.stale {
            self.previous.as_ref().or(self.stats.as_ref())
        } else {
            self.stats.as_ref()
        }
    }

    /// Whether the visible numbers are stale.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Whether a job is running for the current generation.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Last error for the current request.
    pub fn error(&self) -> Option<&ExplorePositionError> {
        self.error.as_ref()
    }

    /// Current generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Games reaching the shown position, as listed below the move statistics.
    pub fn games(&self) -> &[ExploreGame] {
        &self.games
    }

    /// Replaces the game list for the current request.
    pub fn set_games(&mut self, games: Vec<ExploreGame>) {
        self.games = games;
    }

    /// Begins a new exploration, keeping old numbers for the dimmed transition.
    pub fn begin(&mut self, request: ExplorePositionRequest) -> (u64, ExplorePositionRequest) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(stats) = self.stats.take() {
            self.previous = Some(stats);
        }
        self.request = Some(request.clone());
        self.games.clear();
        self.error = None;
        self.running = true;
        self.stale = true;
        (self.generation, request)
    }

    /// Applies a finished result. Returns whether it belongs to the current generation.
    pub fn finish(
        &mut self,
        generation: u64,
        result: Result<PositionStats, ExplorePositionError>,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        self.running = false;
        match result {
            Ok(stats) => {
                self.stats = Some(stats);
                self.previous = None;
                self.error = None;
                self.stale = false;
            }
            Err(error) => {
                self.error = Some(error);
                self.stale = true;
            }
        }
        true
    }

    /// Clears the last error without changing the shown position.
    pub fn dismiss_error(&mut self) {
        self.error = None;
    }
}

#[cfg(test)]
#[allow(
    clippy::cognitive_complexity,
    reason = "state test covers the transition sequence in one place"
)]
mod tests {
    use super::*;
    use crate::filter_games::GameFilter;
    use shakmaty::Chess;
    use std::path::PathBuf;

    fn request() -> ExplorePositionRequest {
        ExplorePositionRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            position: Chess::new(),
            filter: GameFilter::default(),
        }
    }

    #[test]
    fn new_position_keeps_old_numbers_dimmed_until_the_new_result() {
        let mut state = ExplorePositionState::new();
        assert_eq!(state.generation(), 0);
        let (first, _) = state.begin(request());
        assert_eq!(state.generation(), first);
        let old = PositionStats::default();
        assert!(state.finish(first, Ok(old.clone())));
        assert_eq!(state.visible_stats(), Some(&old));
        assert!(!state.is_stale());

        let (second, _) = state.begin(request());
        assert!(state.is_stale());
        assert_eq!(state.visible_stats(), Some(&old));
        assert!(!state.finish(first, Ok(PositionStats::default())));
        let next = PositionStats {
            total: 5,
            moves: Vec::new(),
        };
        assert!(state.finish(second, Ok(next.clone())));
        assert!(!state.is_stale());
        assert_eq!(state.stats(), Some(&next));
        assert_eq!(state.previous(), None);
    }

    #[test]
    fn failure_keeps_old_numbers_and_new_request_clears_the_error() {
        let mut state = ExplorePositionState::new();
        let (generation, _) = state.begin(request());
        assert!(state.finish(generation, Err(ExplorePositionError::Cancelled)));
        assert!(state.error().is_some());
        assert!(state.visible_stats().is_none());
        state.dismiss_error();
        assert!(state.error().is_none());
        let (generation, _) = state.begin(request());
        assert!(state.error().is_none());
        state.finish(generation, Ok(PositionStats::default()));
        assert!(state.stats().is_some());
    }
}
