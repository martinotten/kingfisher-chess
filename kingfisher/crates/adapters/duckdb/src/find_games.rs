//! DuckDB-backed game search, list and load operations.

mod collect_games;
mod fetch_game_ids;
mod list_players;
mod list_tournaments;
mod load_game;
mod query_condition;
mod query_exact;
mod query_page;
mod read_candidate_keys;
mod read_game_row;
mod replay_fields;
mod search_database;

#[cfg(test)]
mod tests;

use kingfisher_app::filter_games::BoardCondition;
use kingfisher_app::find_games::{
    CollectGamesJob, FindGamesError, FindGamesJob, FindGamesPort, FindGamesResult, GameId,
    ListPlayersJob, ListTournamentsJob, LoadGameJob, PlayerPage, TournamentPage,
};
use kingfisher_domain::game_tree::GameTree;

/// DuckDB implementation of the find games port.
#[derive(Clone, Copy, Debug, Default)]
pub struct DuckDbFinder;

impl DuckDbFinder {
    /// Creates a finder.
    pub fn new() -> Self {
        Self
    }
}

/// Runs one search against an already opened snapshot view.
fn find_games_with_search(
    search: &search_database::SearchDatabase,
    mut job: FindGamesJob<'_>,
) -> Result<FindGamesResult, FindGamesError> {
    crate::filter_games::interruptible(
        &search.connection,
        job.cancel,
        || match &job.request.condition {
            Some(BoardCondition::Exact(target)) => query_exact::run_exact(search, &mut job, target),
            Some(condition) => query_condition::run_condition(search, &mut job, condition),
            None => query_page::run_filter_page(search, job.request, job.cancel, job.on_event),
        },
        || FindGamesError::Cancelled,
    )
}

impl FindGamesPort for DuckDbFinder {
    fn find_games(&self, job: FindGamesJob<'_>) -> Result<FindGamesResult, FindGamesError> {
        let search = search_database::open_search(&job.request.database)?;
        find_games_with_search(&search, job)
    }

    fn collect_games(&self, job: CollectGamesJob<'_>) -> Result<Vec<GameId>, FindGamesError> {
        let search = search_database::open_search(&job.request.database)?;
        collect_games::collect_games(&search, &job)
    }

    fn list_players(&self, job: ListPlayersJob<'_>) -> Result<PlayerPage, FindGamesError> {
        list_players::run_players(job.request, job.cancel)
    }

    fn list_tournaments(
        &self,
        job: ListTournamentsJob<'_>,
    ) -> Result<TournamentPage, FindGamesError> {
        list_tournaments::run_tournaments(job.request, job.cancel)
    }

    fn load_game(&self, job: LoadGameJob<'_>) -> Result<GameTree, FindGamesError> {
        load_game::load_game(job.request, job.cancel)
    }
}
