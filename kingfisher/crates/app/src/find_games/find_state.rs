//! Window-independent state of the database search views.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::filter_games::GameFilter;

use super::describe_game::{
    FindGamesProgress, FindGamesRequest, GameCursor, GameId, GameOrder, GameRow,
};
use super::describe_lists::{ListPlayersRequest, ListTournamentsRequest, PlayerRow, TournamentRow};
use super::error::FindGamesError;
use super::load_page_list::PageList;
use super::report_update::FindGamesUpdate;

mod load_find_lists;

/// Which database list is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FindGamesTab {
    /// Games matching the filter.
    #[default]
    Games,
    /// Players in the database.
    Players,
    /// Tournaments in the database.
    Tournaments,
}

/// Largest number of game rows kept in memory; the list footer explains the limit.
pub const MAX_LOADED_ROWS: usize = 50_000;

/// How long typing a filter waits before a new search starts.
pub const FILTER_DELAY: Duration = Duration::from_millis(200);

/// Everything the find-games view displays, owned by the app flow.
#[derive(Clone, Debug)]
pub struct FindGamesState {
    database: PathBuf,
    tab: FindGamesTab,
    request: FindGamesRequest,
    rows: Vec<GameRow>,
    total: Option<u64>,
    next: Option<GameCursor>,
    loading: bool,
    progress: Option<FindGamesProgress>,
    error: Option<FindGamesError>,
    stale: bool,
    awaiting_replacement: bool,
    limit_reached: bool,
    generation: u64,
    filter_due: Option<Instant>,
    selected: Option<GameId>,
    players: PageList<ListPlayersRequest, PlayerRow>,
    tournaments: PageList<ListTournamentsRequest, TournamentRow>,
}

impl FindGamesState {
    /// Creates an empty state for `database` with the default query.
    pub fn new(database: PathBuf) -> Self {
        let request = FindGamesRequest {
            database: database.clone(),
            filter: GameFilter::default(),
            condition: None,
            order: GameOrder::default(),
            after: None,
            limit: super::MAX_PAGE_SIZE,
        };
        Self {
            database,
            tab: FindGamesTab::Games,
            request,
            rows: Vec::new(),
            total: None,
            next: None,
            loading: false,
            progress: None,
            error: None,
            stale: false,
            awaiting_replacement: false,
            limit_reached: false,
            generation: 0,
            filter_due: None,
            selected: None,
            players: PageList::default(),
            tournaments: PageList::default(),
        }
    }

    /// Database path.
    pub fn database(&self) -> &Path {
        &self.database
    }

    /// Chosen result tab.
    pub fn tab(&self) -> FindGamesTab {
        self.tab
    }

    /// Switches the visible list without discarding loaded data.
    pub fn set_tab(&mut self, tab: FindGamesTab) {
        self.tab = tab;
    }

    /// Current game query, without a cursor.
    pub fn request(&self) -> &FindGamesRequest {
        &self.request
    }

    /// Mutable access to the filter before starting a new query.
    pub fn filter_mut(&mut self) -> &mut GameFilter {
        &mut self.request.filter
    }

    /// Current filter.
    pub fn filter(&self) -> &GameFilter {
        &self.request.filter
    }

    /// Current sort order.
    pub fn order(&self) -> GameOrder {
        self.request.order
    }

    /// Page limit.
    pub fn limit(&self) -> usize {
        self.request.limit
    }

    /// Loaded game rows.
    pub fn rows(&self) -> std::slice::Iter<'_, GameRow> {
        self.rows.iter()
    }

    /// One loaded row without copying the whole row list.
    pub fn row(&self, index: usize) -> Option<&GameRow> {
        self.rows.get(index)
    }

    /// Number of loaded rows.
    pub fn loaded_rows(&self) -> usize {
        self.rows.len()
    }

    /// Total matching games once known.
    pub fn total(&self) -> Option<u64> {
        self.total
    }

    /// Whether another game page is available.
    pub fn has_more_games(&self) -> bool {
        self.next.is_some() && self.rows.len() < MAX_LOADED_ROWS
    }

    /// Whether loading stopped at the row limit before all matches were loaded.
    pub fn is_limited(&self) -> bool {
        self.limit_reached
    }

    /// Whether a game page job is running.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// Current condition scan progress, if any.
    pub fn progress(&self) -> Option<FindGamesProgress> {
        self.progress
    }

    /// Last game-query error.
    pub fn error(&self) -> Option<&FindGamesError> {
        self.error.as_ref()
    }

    /// Whether the visible rows are from an older query or a failed refresh.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Current search generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Selected row index, derived from the selected game id.
    pub fn selected(&self) -> Option<usize> {
        let id = self.selected?;
        self.rows.iter().position(|row| row.id == id)
    }

    /// Selected game id, if that game is still loaded.
    pub fn selected_game(&self) -> Option<GameId> {
        self.selected()
            .and_then(|index| self.rows.get(index))
            .map(|row| row.id)
    }

    /// Selects a row and remembers its game id.
    pub fn select(&mut self, index: usize) -> Option<GameId> {
        let id = self.rows.get(index)?.id;
        self.selected = Some(id);
        Some(id)
    }

    /// Selects a game by id when it is loaded.
    pub fn select_game(&mut self, id: GameId) -> bool {
        if self.rows.iter().any(|row| row.id == id) {
            self.selected = Some(id);
            true
        } else {
            false
        }
    }

    /// Clears the selection.
    pub fn clear_selection(&mut self) {
        self.selected = None;
    }

    fn prepare_filter_request(&self, request: &mut FindGamesRequest) {
        request.database = self.database.clone();
        request.after = None;
    }

    /// Records a typed filter draft and schedules it for [`FILTER_DELAY`].
    pub fn schedule_filter(
        &mut self,
        mut request: FindGamesRequest,
        now: Instant,
    ) -> FindGamesRequest {
        self.prepare_filter_request(&mut request);
        self.request = request.clone();
        self.filter_due = Some(now + FILTER_DELAY);
        request
    }

    /// Applies a filter immediately, for Enter and discrete filter choices.
    pub fn submit_filter(&mut self, mut request: FindGamesRequest) -> FindGamesRequest {
        self.prepare_filter_request(&mut request);
        self.request = request.clone();
        self.filter_due = None;
        request
    }

    /// When the pending typed filter becomes due.
    pub fn next_filter_deadline(&self) -> Option<Instant> {
        self.filter_due
    }

    /// Returns the pending filter once its deadline has passed.
    pub fn take_due_filter(&mut self, now: Instant) -> Option<FindGamesRequest> {
        let due = self.filter_due?;
        if now < due {
            return None;
        }
        self.filter_due = None;
        Some(self.request.clone())
    }

    /// Drops a pending typed filter without starting a search.
    pub fn cancel_pending_filter(&mut self) {
        self.filter_due = None;
    }

    /// Starts a fresh first-page query, keeping old rows visible as stale until
    /// the first hits or the end of the new search arrive.
    pub fn begin_games(&mut self, mut request: FindGamesRequest) -> (u64, FindGamesRequest) {
        self.prepare_filter_request(&mut request);
        self.filter_due = None;
        self.request = request;
        self.generation = self.generation.wrapping_add(1);
        self.loading = true;
        self.progress = None;
        self.error = None;
        self.next = None;
        self.limit_reached = false;
        self.awaiting_replacement = !self.rows.is_empty();
        self.stale = self.awaiting_replacement;
        (self.generation, self.request.clone())
    }

    /// Starts the next page of the current query when one can be requested.
    pub fn begin_next_games_page(&mut self) -> Option<(u64, FindGamesRequest)> {
        if self.loading || self.rows.len() >= MAX_LOADED_ROWS {
            return None;
        }
        let cursor = self.next?;
        self.loading = true;
        self.error = None;
        let mut request = self.request.clone();
        request.after = Some(cursor);
        request.limit = request
            .limit
            .min(MAX_LOADED_ROWS.saturating_sub(self.rows.len()))
            .max(1);
        Some((self.generation, request))
    }

    /// Applies one update from the game query job. Returns whether it belonged to the current query.
    pub fn apply_games_update(&mut self, generation: u64, update: FindGamesUpdate) -> bool {
        if generation != self.generation {
            return false;
        }
        match update {
            FindGamesUpdate::Hits(rows) => {
                if self.awaiting_replacement {
                    self.rows.clear();
                    self.total = None;
                    self.awaiting_replacement = false;
                    self.stale = false;
                }
                self.rows.extend(rows);
                self.rows.truncate(MAX_LOADED_ROWS);
            }
            FindGamesUpdate::Progress(progress) => self.progress = Some(progress),
            FindGamesUpdate::Count(total) => self.total = Some(total),
            FindGamesUpdate::Finished(result) => self.finish_games(result),
        }
        true
    }

    fn finish_games(
        &mut self,
        result: Result<super::describe_game::FindGamesResult, FindGamesError>,
    ) {
        self.loading = false;
        self.progress = None;
        match result {
            Ok(result) => {
                if self.awaiting_replacement {
                    self.rows.clear();
                    self.total = None;
                    self.awaiting_replacement = false;
                    self.stale = false;
                }
                self.total = result.total.or(self.total);
                if result.next.is_some() && self.rows.len() >= MAX_LOADED_ROWS {
                    self.limit_reached = true;
                    self.next = None;
                } else {
                    self.next = result.next;
                }
            }
            Err(error) => {
                self.error = Some(error);
                self.awaiting_replacement = false;
                self.stale = !self.rows.is_empty();
            }
        }
    }

    /// Marks the current rows as stale while keeping them visible.
    pub fn mark_stale(&mut self) {
        self.stale = true;
    }

    /// Clears the last query error without discarding loaded rows.
    pub fn dismiss_error(&mut self) {
        self.error = None;
    }

    /// Clears list-tab errors.
    pub fn dismiss_list_error(&mut self) {
        self.players.dismiss_error();
        self.tournaments.dismiss_error();
    }
}

#[cfg(test)]
#[allow(
    clippy::cognitive_complexity,
    clippy::disallowed_methods,
    clippy::too_many_lines,
    reason = "state tests exercise several transitions with explicit clock values"
)]
mod tests {
    use super::*;
    use crate::find_games::describe_lists::{PlayerPage, TournamentPage};
    use crate::find_games::report_update::FindGamesUpdate;
    use crate::find_games::{GameSort, SortDirection};
    use std::mem::size_of;
    use std::path::Path;

    fn request() -> FindGamesRequest {
        FindGamesRequest {
            database: PathBuf::from("/tmp/a.duckdb"),
            filter: GameFilter::default(),
            condition: None,
            order: GameOrder::default(),
            after: None,
            limit: 2,
        }
    }

    fn row(id: u64) -> GameRow {
        GameRow {
            id: GameId(id),
            white: Some(format!("W{id}")),
            white_rating: Some(2000),
            white_title: None,
            black: None,
            black_rating: None,
            black_title: None,
            event: None,
            site: None,
            round: None,
            date: None,
            result: kingfisher_domain::game_tree::Outcome::Unknown,
            time_control: None,
            ply_count: 0,
            matched_ply: None,
        }
    }

    #[test]
    fn row_limit_is_within_twenty_megabytes() {
        assert!(size_of::<GameRow>() * MAX_LOADED_ROWS <= 20 * 1024 * 1024);
    }

    #[test]
    fn new_query_keeps_old_rows_until_first_hits_and_ignores_late_updates() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (old, _) = state.begin_games(request());
        assert!(state.apply_games_update(old, FindGamesUpdate::Hits(vec![row(7)])));
        assert!(state.apply_games_update(
            old,
            FindGamesUpdate::Finished(Ok(super::super::describe_game::FindGamesResult {
                total: Some(1),
                returned: 1,
                next: None,
            }))
        ));
        let mut second = request();
        second.order = GameOrder {
            sort: GameSort::Date,
            direction: SortDirection::Ascending,
        };
        let (new, _) = state.begin_games(second);
        assert_ne!(old, new);
        assert!(state.is_stale());
        assert_eq!(state.rows().len(), 1);
        assert_eq!(state.rows().next().map(|row| row.id), Some(GameId(7)));
        assert!(!state.apply_games_update(old, FindGamesUpdate::Hits(vec![row(1)])));
        assert!(state.apply_games_update(new, FindGamesUpdate::Hits(vec![row(9), row(8)])));
        assert!(!state.is_stale());
        assert_eq!(
            state.rows().map(|row| row.id).collect::<Vec<_>>(),
            [GameId(9), GameId(8)]
        );
        assert_eq!(state.total(), None);
        assert!(state.apply_games_update(new, FindGamesUpdate::Count(44)));
        assert_eq!(state.total(), Some(44));
    }

    #[test]
    fn empty_finished_query_replaces_old_rows_and_error_keeps_them_stale() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (generation, _) = state.begin_games(request());
        state.apply_games_update(generation, FindGamesUpdate::Hits(vec![row(1)]));
        let (next, _) = state.begin_games(request());
        state.apply_games_update(
            next,
            FindGamesUpdate::Finished(Ok(super::super::describe_game::FindGamesResult::default())),
        );
        assert_eq!(state.rows().len(), 0);
        assert!(!state.is_stale());

        let (third, _) = state.begin_games(request());
        state.apply_games_update(third, FindGamesUpdate::Hits(vec![row(1)]));
        let (fourth, _) = state.begin_games(request());
        state.apply_games_update(
            fourth,
            FindGamesUpdate::Finished(Err(FindGamesError::DatabaseNotFound(PathBuf::from("x")))),
        );
        assert_eq!(state.rows().len(), 1);
        assert!(state.is_stale());
        assert!(state.error().is_some());
        state.dismiss_error();
        assert!(state.error().is_none());
    }

    #[test]
    fn pages_stop_at_the_limit_and_selection_stays_on_the_game_id() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (generation, _) = state.begin_games(request());
        let rows: Vec<GameRow> = (0..MAX_LOADED_ROWS as u64).map(|i| row(i + 1)).collect();
        state.apply_games_update(generation, FindGamesUpdate::Hits(rows));
        assert_eq!(state.loaded_rows(), MAX_LOADED_ROWS);
        assert!(!state.is_limited());
        assert_eq!(state.select(0), Some(GameId(1)));
        assert!(state.select_game(GameId(9)));
        assert_eq!(state.selected(), Some(8));
        assert_eq!(state.selected_game(), Some(GameId(9)));
        assert!(!state.select_game(GameId(MAX_LOADED_ROWS as u64 + 1)));
        state.apply_games_update(
            generation,
            FindGamesUpdate::Finished(Ok(super::super::describe_game::FindGamesResult {
                total: Some((MAX_LOADED_ROWS + 10) as u64),
                returned: MAX_LOADED_ROWS,
                next: Some(GameCursor {
                    sort_key: 1,
                    id: GameId(1),
                }),
            })),
        );
        assert!(state.is_limited());
        assert!(!state.has_more_games());
        assert!(state.begin_next_games_page().is_none());
        assert_eq!(state.selected_game(), Some(GameId(9)));
    }

    #[test]
    fn pages_are_requested_from_the_cursor_and_bounded_by_the_remaining_limit() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (generation, first) = state.begin_games(request());
        assert_eq!(first.after, None);
        assert!(state.begin_next_games_page().is_none());
        state.apply_games_update(
            generation,
            FindGamesUpdate::Finished(Ok(super::super::describe_game::FindGamesResult {
                total: Some(3),
                returned: 2,
                next: Some(GameCursor {
                    sort_key: 2,
                    id: GameId(2),
                }),
            })),
        );
        let (page_generation, next) = state.begin_next_games_page().unwrap();
        assert_eq!(page_generation, generation);
        assert_eq!(next.after.map(|cursor| cursor.id), Some(GameId(2)));
        assert!(state.begin_next_games_page().is_none());
        let (fresh, _) = state.begin_games(request());
        assert!(!state.apply_games_update(page_generation, FindGamesUpdate::Hits(vec![row(1)])));
        assert_eq!(fresh, generation.wrapping_add(1));
    }

    #[test]
    fn list_pages_filter_stale_results_and_cancel_existing_work() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (old, first) = state.begin_players(ListPlayersRequest::new(PathBuf::new()));
        assert_eq!(first.database, Path::new("/tmp/a.duckdb"));
        assert!(state.players_loading());
        assert!(state.begin_next_players_page().is_none());
        let (new, _) = state.begin_players(ListPlayersRequest::new(PathBuf::new()));
        assert_ne!(old, new);
        assert!(!state.apply_players_page(
            old,
            Ok(PlayerPage {
                rows: vec![PlayerRow {
                    name: "Old".into(),
                    highest_rating: None,
                    games: 1,
                }],
                total: 1,
                next: None,
            }),
        ));
        assert!(state.apply_players_page(
            new,
            Ok(PlayerPage {
                rows: vec![PlayerRow {
                    name: "New".into(),
                    highest_rating: Some(2500),
                    games: 3,
                }],
                total: 1,
                next: Some(super::super::describe_lists::PlayerCursor {
                    sort_key: 2500,
                    name: "New".into(),
                }),
            }),
        ));
        assert_eq!(state.player_total(), Some(1));
        assert!(state.apply_players_page(
            new,
            Err(FindGamesError::DatabaseNotFound(PathBuf::from("x")))
        ));
        assert!(state.players_error().is_some());
        state.dismiss_list_error();
        assert!(state.players_error().is_none());
        assert_eq!(
            state
                .player_request()
                .map(|request| request.database.as_path()),
            Some(Path::new("/tmp/a.duckdb"))
        );
        assert!(!state.players_loading());
        assert!(state.selected_player().is_none());
        assert_eq!(
            state.select_player(0).map(|row| row.name.as_str()),
            Some("New")
        );
        let (page_gen, next) = state.begin_next_players_page().unwrap();
        assert_eq!(page_gen, new);
        assert_eq!(next.after.map(|cursor| cursor.name), Some("New".into()));

        let (tour_gen, _) = state.begin_tournaments(ListTournamentsRequest::new(PathBuf::new()));
        assert!(state.tournaments_loading());
        assert!(state.begin_next_tournaments_page().is_none());
        assert!(state.apply_tournaments_page(
            tour_gen,
            Err(FindGamesError::DatabaseNotFound(PathBuf::from("x"))),
        ));
        assert!(state.tournaments_error().is_some());
        state.dismiss_list_error();
        assert!(state.tournaments_error().is_none());
        assert!(state.apply_tournaments_page(
            tour_gen,
            Ok(TournamentPage {
                rows: vec![TournamentRow {
                    name: "Tata".into(),
                    games: 5,
                }],
                total: 1,
                next: Some(super::super::describe_lists::TournamentCursor {
                    sort_key: 5,
                    name: "Tata".into(),
                }),
            }),
        ));
        assert_eq!(state.tournament_total(), Some(1));
        assert_eq!(
            state
                .tournament_request()
                .map(|request| request.database.as_path()),
            Some(Path::new("/tmp/a.duckdb"))
        );
        assert!(!state.tournaments_loading());
        assert!(state.selected_tournament().is_none());
        assert!(state.select_tournament(0).is_some());
        let (tour_page_gen, next) = state.begin_next_tournaments_page().unwrap();
        assert_eq!(tour_page_gen, tour_gen);
        assert_eq!(next.after.map(|cursor| cursor.name), Some("Tata".into()));
        state.dismiss_list_error();
    }

    #[test]
    fn accessors_and_edge_queries_keep_selection_and_report_state() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        assert_eq!(state.database(), Path::new("/tmp/a.duckdb"));
        assert_eq!(state.tab(), FindGamesTab::Games);
        assert_eq!(state.request().database, PathBuf::from("/tmp/a.duckdb"));
        assert_eq!(state.filter().players.len(), 0);
        assert_eq!(state.limit(), crate::find_games::MAX_PAGE_SIZE);
        assert_eq!(state.order().sort, GameSort::Id);
        assert_eq!(state.loaded_rows(), 0);
        assert_eq!(state.total(), None);
        assert!(!state.has_more_games());
        assert!(!state.loading());
        assert!(state.progress().is_none());
        assert!(state.error().is_none());
        assert!(!state.is_stale());
        assert_eq!(state.generation(), 0);
        assert_eq!(state.selected(), None);
        assert_eq!(state.selected_game(), None);
        assert_eq!(state.select(0), None);
        state.clear_selection();
        state.mark_stale();
        assert!(state.is_stale());
        state.dismiss_error();
        let (generation, _) = state.begin_games(request());
        assert_eq!(state.generation(), generation);
        assert!(state.begin_next_games_page().is_none());
        assert!(state.apply_games_update(
            generation,
            FindGamesUpdate::Progress(FindGamesProgress::default())
        ));
        assert!(state.progress().is_some());
        state.filter_mut().event = Some("Event".into());
        assert_eq!(state.filter().event.as_deref(), Some("Event"));
        state.set_tab(FindGamesTab::Tournaments);
        assert_eq!(state.tab(), FindGamesTab::Tournaments);
        assert!(state.apply_games_update(
            generation,
            FindGamesUpdate::Finished(Err(FindGamesError::DatabaseNotFound(PathBuf::from("x"))))
        ));
        assert!(state.error().is_some());
        assert!(!state.is_stale());
        state.dismiss_error();
        assert!(state.begin_next_games_page().is_none());
    }

    #[test]
    fn typed_filters_wait_two_hundred_milliseconds_and_submit_at_once() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let start = Instant::now();
        let mut typed = request();
        typed.filter.event = Some("Magnus".into());
        state.schedule_filter(typed.clone(), start);
        assert_eq!(state.next_filter_deadline(), Some(start + FILTER_DELAY));
        assert_eq!(state.filter().event.as_deref(), Some("Magnus"));
        assert_eq!(
            state.take_due_filter(start + Duration::from_millis(199)),
            None
        );
        let mut next = typed.clone();
        next.filter.event = Some("Magnus C".into());
        state.schedule_filter(next, start + Duration::from_millis(100));
        assert_eq!(
            state.take_due_filter(start + FILTER_DELAY),
            None,
            "a newer key restarts the wait"
        );
        let due = state.take_due_filter(start + FILTER_DELAY + Duration::from_millis(100));
        assert_eq!(
            due.map(|item| item.filter.event),
            Some(Some("Magnus C".into()))
        );
        assert_eq!(state.next_filter_deadline(), None);

        state.schedule_filter(typed.clone(), start);
        state.cancel_pending_filter();
        assert_eq!(state.next_filter_deadline(), None);
        let mut submitted = typed;
        submitted.filter.event = Some("Magnus Carlsen".into());
        let request = state.submit_filter(submitted);
        assert_eq!(request.filter.event.as_deref(), Some("Magnus Carlsen"));
        assert_eq!(state.take_due_filter(start + Duration::from_secs(10)), None);
    }
}
