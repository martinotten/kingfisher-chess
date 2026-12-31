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

use tokio::runtime::Handle;

use crate::run_jobs::{JobSlot, Reporter, Updates};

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

/// Starts game searches and owns their state.
pub struct FindGamesFlow {
    port: Arc<dyn FindGamesPort>,
    slot: JobSlot<FindGamesUpdate>,
}

impl FindGamesFlow {
    /// Creates a flow over `port`.
    pub fn new(port: Arc<dyn FindGamesPort>) -> Self {
        Self {
            port,
            slot: JobSlot::new(),
        }
    }

    /// Checks `request` and starts a blocking game search job.
    ///
    /// The first page (`after` is `None`) counts every matching game and
    /// reports that total in [`FindGamesUpdate::Count`] after the rows. Later
    /// pages only search until the page is full, report no count, and return
    /// `total: None`. Each page opens a fresh snapshot: if an import finishes
    /// between pages, newly imported games can appear on a later page when
    /// they sort after the cursor, while the games of the first page's order
    /// are neither duplicated nor skipped.
    ///
    /// # Errors
    ///
    /// Returns a validation error without starting work.
    pub fn start(
        &mut self,
        runtime: &Handle,
        request: FindGamesRequest,
    ) -> Result<Updates<FindGamesUpdate>, FindGamesError> {
        validate_request::validate_find(&request)?;
        let port = Arc::clone(&self.port);
        Ok(self.slot.start_blocking(runtime, move |cancel, reporter| {
            run_search(&*port, &request, &cancel, &reporter);
        }))
    }

    /// Validates and runs one game page search synchronously, reporting page events.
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

    /// Cancels the running job, if any.
    pub fn cancel(&mut self) {
        self.slot.cancel();
    }

    /// Whether a search job is running.
    pub fn is_running(&self) -> bool {
        self.slot.is_running()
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

fn run_search(
    port: &dyn FindGamesPort,
    request: &FindGamesRequest,
    cancel: &crate::run_jobs::Cancel,
    reporter: &Reporter<FindGamesUpdate>,
) {
    let mut on_event = |event| report_event(event, reporter);
    let result = port.find_games(FindGamesJob {
        request,
        cancel,
        on_event: &mut on_event,
    });
    reporter.report(FindGamesUpdate::Finished(result));
}

fn report_event(event: FindGamesEvent, reporter: &Reporter<FindGamesUpdate>) {
    if let FindGamesEvent::Progress(progress) = event {
        reporter.report_latest(FindGamesUpdate::Progress(progress));
    } else {
        reporter.report(FindGamesUpdate::from(event));
    }
}
