//! The find games port and job values.

use kingfisher_domain::game_tree::GameTree;

use crate::run_jobs::Cancel;

use super::describe_game::{FindGamesEvent, FindGamesRequest, FindGamesResult, GameId};
use super::describe_lists::{
    ListPlayersRequest, ListTournamentsRequest, LoadGameRequest, PlayerPage, TournamentPage,
};
use super::error::FindGamesError;

/// A find games job with its event listener.
pub struct FindGamesJob<'a> {
    /// What to search for.
    pub request: &'a FindGamesRequest,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
    /// Receives page hit batches, progress and the total.
    pub on_event: &'a mut dyn FnMut(FindGamesEvent),
}

/// A job that collects every game of a search.
pub struct CollectGamesJob<'a> {
    /// What to search for. Order, cursor and limit do not matter.
    pub request: &'a FindGamesRequest,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
}

/// A player list job.
pub struct ListPlayersJob<'a> {
    /// What to list.
    pub request: &'a ListPlayersRequest,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
}

/// A tournament list job.
pub struct ListTournamentsJob<'a> {
    /// What to list.
    pub request: &'a ListTournamentsRequest,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
}

/// A single game load job.
pub struct LoadGameJob<'a> {
    /// Which game to open.
    pub request: &'a LoadGameRequest,
    /// Cancellation signal.
    pub cancel: &'a Cancel,
}

/// Storage port for database searches, lists and game loads.
pub trait FindGamesPort: Send + Sync {
    /// Searches one page of games. The first page (`after` is `None`) reports
    /// the total after the rows; later pages stop once the page is full.
    fn find_games(&self, job: FindGamesJob<'_>) -> Result<FindGamesResult, FindGamesError>;
    /// Collects the numbers of all matching games in ascending order.
    fn collect_games(&self, job: CollectGamesJob<'_>) -> Result<Vec<GameId>, FindGamesError>;
    /// Lists players matching a text filter.
    fn list_players(&self, job: ListPlayersJob<'_>) -> Result<PlayerPage, FindGamesError>;
    /// Lists tournaments matching a text filter.
    fn list_tournaments(
        &self,
        job: ListTournamentsJob<'_>,
    ) -> Result<TournamentPage, FindGamesError>;
    /// Loads one game as a game tree.
    fn load_game(&self, job: LoadGameJob<'_>) -> Result<GameTree, FindGamesError>;
}
