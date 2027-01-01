//! Search and browse games in a database.

mod build_position_condition;
mod describe_game;
mod describe_lists;
mod error;
mod find_state;
mod load_page_list;
mod port;
mod report_update;
mod validate_request;

#[cfg(test)]
mod tests;

use std::sync::Arc;

pub use build_position_condition::PositionMatch;
pub use describe_game::{
    FindGamesEvent, FindGamesProgress, FindGamesRequest, FindGamesResult, GameCursor, GameId,
    GameOrder, GameRow, GameSort, MAX_PAGE_SIZE, SortDirection,
};
pub use describe_lists::{
    ListPlayersRequest, ListTournamentsRequest, LoadGameRequest, PlayerCursor, PlayerPage,
    PlayerRow, PlayerSort, TournamentCursor, TournamentPage, TournamentRow, TournamentSort,
};
pub use error::FindGamesError;
pub use find_state::{FILTER_DELAY, FindGamesState, FindGamesTab, MAX_LOADED_ROWS};
pub use port::{
    CollectGamesJob, FindGamesJob, FindGamesPort, ListPlayersJob, ListTournamentsJob, LoadGameJob,
};
pub use report_update::FindGamesUpdate;

use kingfisher_domain::game_tree::GameTree;

/// Checks game searches before the port works on them.
pub struct FindGamesFlow {
    port: Arc<dyn FindGamesPort>,
}

impl FindGamesFlow {
    /// Creates a flow over `port`.
    pub fn new(port: Arc<dyn FindGamesPort>) -> Self {
        Self { port }
    }

    /// Validates and runs one game page search and reports page events.
    ///
    /// # Errors
    ///
    /// Returns a validation or database error.
    pub fn search(
        &self,
        request: &FindGamesRequest,
        cancel: &crate::run_jobs::Cancel,
        on_event: &mut dyn FnMut(FindGamesEvent),
    ) -> Result<FindGamesResult, FindGamesError> {
        validate_request::validate_find(request)?;
        self.port.find_games(FindGamesJob {
            request,
            cancel,
            on_event,
        })
    }

    /// Collects the numbers of all games that `request` finds, in ascending order.
    ///
    /// # Errors
    ///
    /// Returns a validation or database error.
    pub fn collect(
        &self,
        request: &FindGamesRequest,
        cancel: &crate::run_jobs::Cancel,
    ) -> Result<Vec<GameId>, FindGamesError> {
        validate_request::validate_find(request)?;
        self.port.collect_games(CollectGamesJob { request, cancel })
    }

    /// Lists players matching a text filter.
    ///
    /// # Errors
    ///
    /// Returns the validation or database error.
    pub fn list_players(
        &self,
        request: &ListPlayersRequest,
        cancel: &crate::run_jobs::Cancel,
    ) -> Result<PlayerPage, FindGamesError> {
        validate_request::validate_players(request)?;
        self.port.list_players(ListPlayersJob { request, cancel })
    }

    /// Lists tournaments matching a text filter.
    ///
    /// # Errors
    ///
    /// Returns the validation or database error.
    pub fn list_tournaments(
        &self,
        request: &ListTournamentsRequest,
        cancel: &crate::run_jobs::Cancel,
    ) -> Result<TournamentPage, FindGamesError> {
        validate_request::validate_tournaments(request)?;
        self.port
            .list_tournaments(ListTournamentsJob { request, cancel })
    }

    /// Loads one game as a game tree.
    ///
    /// # Errors
    ///
    /// Returns the validation, missing game or database error.
    pub fn load_game(
        &self,
        request: &LoadGameRequest,
        cancel: &crate::run_jobs::Cancel,
    ) -> Result<GameTree, FindGamesError> {
        validate_request::validate_load(request)?;
        self.port.load_game(LoadGameJob { request, cancel })
    }
}
