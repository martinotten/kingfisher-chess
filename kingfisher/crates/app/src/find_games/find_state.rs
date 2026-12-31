//! Window-independent state of the database search views.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::filter_games::GameFilter;

use super::describe_game::{FindGamesProgress, FindGamesRequest, GameId, GameOrder, GameRow};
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
    games: PageList<FindGamesRequest, GameRow>,
    players: PageList<ListPlayersRequest, PlayerRow>,
    tournaments: PageList<ListTournamentsRequest, TournamentRow>,
}

impl FindGamesState {
    /// Creates an empty state for `database` with the default query.
    pub fn new(database: PathBuf) -> Self {
        let request = FindGamesRequest {
            database: database.clone(),
            ..FindGamesRequest::default()
        };
        Self {
            database,
            tab: FindGamesTab::Games,
            games: PageList::with_request(request, MAX_LOADED_ROWS),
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
        self.games.request()
    }

    /// Mutable access to the filter before starting a new query.
    pub fn filter_mut(&mut self) -> &mut GameFilter {
        &mut self.games.request_mut().filter
    }

    /// Current filter.
    pub fn filter(&self) -> &GameFilter {
        &self.request().filter
    }

    /// Whether the search leaves out some games, as far as its words say.
    pub fn is_filtered(&self) -> bool {
        let request = self.request();
        request.condition.is_some() || request.filter != GameFilter::default()
    }

    /// Current sort order.
    pub fn order(&self) -> GameOrder {
        self.request().order
    }

    /// Page limit.
    pub fn limit(&self) -> usize {
        self.request().limit
    }

    /// Loaded game rows.
    pub fn rows(&self) -> std::slice::Iter<'_, GameRow> {
        self.games.rows().iter()
    }

    /// One loaded row without copying the whole row list.
    pub fn row(&self, index: usize) -> Option<&GameRow> {
        self.games.rows().get(index)
    }

    /// Number of loaded rows.
    pub fn loaded_rows(&self) -> usize {
        self.games.rows().len()
    }

    /// Total matching games once known.
    pub fn total(&self) -> Option<u64> {
        self.games.total()
    }

    /// Whether another game page is available.
    pub fn has_more_games(&self) -> bool {
        self.games.has_more()
    }

    /// Whether loading stopped at the row limit before all matches were loaded.
    pub fn is_limited(&self) -> bool {
        self.games.is_limited()
    }

    /// Whether a game page job is running.
    pub fn loading(&self) -> bool {
        self.games.loading()
    }

    /// Current condition scan progress, if any.
    pub fn progress(&self) -> Option<FindGamesProgress> {
        self.games.progress()
    }

    /// Last game-query error.
    pub fn error(&self) -> Option<&FindGamesError> {
        self.games.error()
    }

    /// Whether the visible rows belong to an older query.
    pub fn is_stale(&self) -> bool {
        self.games.is_stale()
    }

    /// Current search generation.
    pub fn generation(&self) -> u64 {
        self.games.generation()
    }

    /// Selected row index, derived from the selected game id.
    pub fn selected(&self) -> Option<usize> {
        self.games.selected()
    }

    /// Selected game id, if that game is still loaded.
    pub fn selected_game(&self) -> Option<GameId> {
        self.games.selected_row().map(|row| row.id)
    }

    /// Selects a row and remembers its game id.
    pub fn select(&mut self, index: usize) -> Option<GameId> {
        let row = self.games.rows().get(index)?;
        let id = row.id;
        self.games.select_key(&id);
        Some(id)
    }

    /// Selects a game by id when it is loaded.
    pub fn select_game(&mut self, id: GameId) -> bool {
        self.games.select_key(&id)
    }

    /// Drops a deleted game from the loaded rows, without searching again.
    pub fn remove_game(&mut self, id: GameId) -> bool {
        self.games.remove_key(&id)
    }

    /// Records a typed filter draft and schedules it for [`FILTER_DELAY`].
    pub fn schedule_filter(&mut self, request: FindGamesRequest, now: Instant) -> FindGamesRequest {
        self.games.schedule(request, &self.database, now)
    }

    /// Applies a filter immediately, for Enter and discrete filter choices.
    pub fn submit_filter(&mut self, request: FindGamesRequest) -> FindGamesRequest {
        self.games.submit(request, &self.database)
    }

    /// When the pending typed filter becomes due.
    pub fn next_filter_deadline(&self) -> Option<Instant> {
        self.games.next_deadline()
    }

    /// Returns the pending filter once its deadline has passed.
    pub fn take_due_filter(&mut self, now: Instant) -> Option<FindGamesRequest> {
        self.games.take_due(now)
    }

    /// Drops a pending typed filter without starting a search.
    pub fn cancel_pending_filter(&mut self) {
        self.games.cancel_pending();
    }

    /// Starts a fresh first-page query, keeping old rows visible as stale until
    /// the first hits or the end of the new search arrive.
    pub fn begin_games(&mut self, request: FindGamesRequest) -> (u64, FindGamesRequest) {
        self.games.begin(request, &self.database)
    }

    /// Starts the next page of the current query when one can be requested.
    pub fn begin_next_games_page(&mut self) -> Option<(u64, FindGamesRequest)> {
        let (generation, mut request) = self.games.begin_next()?;
        let remaining = MAX_LOADED_ROWS.saturating_sub(self.games.rows().len());
        request.limit = request.limit.min(remaining).max(1);
        Some((generation, request))
    }

    /// Applies one update from the game query job. Returns whether it belonged to the current query.
    pub fn apply_games_update(&mut self, generation: u64, update: FindGamesUpdate) -> bool {
        match update {
            FindGamesUpdate::Hits(rows) => self.games.apply_hits(generation, rows),
            FindGamesUpdate::Progress(progress) => self.games.apply_progress(generation, progress),
            FindGamesUpdate::Count(total) => self.games.apply_count(generation, total),
            FindGamesUpdate::Finished(result) => self.games.finish_games(generation, result),
        }
    }

    /// Marks the current rows as belonging to an older query.
    pub fn mark_stale(&mut self) {
        self.games.mark_stale();
    }

    /// Clears the last query error without discarding loaded rows.
    pub fn dismiss_error(&mut self) {
        self.games.dismiss_error();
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
    use crate::find_games::{GameCursor, GameSort, SortDirection};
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
    fn a_deleted_game_leaves_the_list_and_its_neighbour_is_selected() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (search, _) = state.begin_games(request());
        state.apply_games_update(search, FindGamesUpdate::Hits(vec![row(7), row(8), row(9)]));
        state.apply_games_update(search, FindGamesUpdate::Count(3));
        assert!(state.select_game(GameId(8)));
        assert!(!state.remove_game(GameId(1)));
        assert_eq!(state.total(), Some(3));
        assert!(state.remove_game(GameId(8)));
        assert_eq!(state.selected_game(), Some(GameId(9)));
        assert_eq!((state.loaded_rows(), state.total()), (2, Some(2)));
        assert!(state.remove_game(GameId(9)));
        assert_eq!(
            state.selected_game(),
            Some(GameId(7)),
            "the last row went away"
        );
        assert!(state.select_game(GameId(7)));
        assert!(state.remove_game(GameId(7)));
        assert_eq!((state.selected_game(), state.total()), (None, Some(0)));
    }

    #[test]
    fn deleting_another_game_keeps_the_selection() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (search, _) = state.begin_games(request());
        state.apply_games_update(search, FindGamesUpdate::Hits(vec![row(7), row(8)]));
        assert!(state.select_game(GameId(8)));
        assert!(state.remove_game(GameId(7)));
        assert_eq!(state.selected_game(), Some(GameId(8)));
        assert_eq!(state.total(), None, "not counted yet");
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
        second.database = PathBuf::from("/tmp/elsewhere.duckdb");
        let (new, sent) = state.begin_games(second);
        assert_eq!(sent.database, Path::new("/tmp/a.duckdb"));
        assert_eq!(state.order(), sent.order);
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
        assert_eq!(state.row(1).map(|row| row.id), Some(GameId(8)));
        assert_eq!(state.row(2), None);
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
        assert!(state.has_more_games());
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
                total: 2,
                next: Some(super::super::describe_lists::PlayerCursor {
                    sort_key: 2500,
                    name: "New".into(),
                }),
            }),
        ));
        assert_eq!(state.player_total(), Some(2));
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
            state.select_player("New").map(|row| row.name.as_str()),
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
                total: 2,
                next: Some(super::super::describe_lists::TournamentCursor {
                    sort_key: 5,
                    name: "Tata".into(),
                }),
            }),
        ));
        assert_eq!(state.tournament_total(), Some(2));
        assert_eq!(state.tournaments().len(), 1);
        assert_eq!(
            state
                .tournament_request()
                .map(|request| request.database.as_path()),
            Some(Path::new("/tmp/a.duckdb"))
        );
        assert!(!state.tournaments_loading());
        assert!(state.selected_tournament().is_none());
        assert!(state.select_tournament("Tata").is_some());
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
        assert!(state.player_request().is_none());
        assert!(state.tournament_request().is_none());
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

    #[test]
    fn a_list_that_shows_every_game_offers_no_further_page() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (generation, _) = state.begin_games(request());
        state.apply_games_update(generation, FindGamesUpdate::Hits(vec![row(1), row(2)]));
        for (total, more) in [(2, false), (3, true)] {
            state.apply_games_update(
                generation,
                FindGamesUpdate::Finished(Ok(super::super::describe_game::FindGamesResult {
                    total: Some(total),
                    returned: 2,
                    next: Some(GameCursor {
                        sort_key: 2,
                        id: GameId(2),
                    }),
                })),
            );
            assert_eq!(state.has_more_games(), more, "{total}");
        }
    }

    #[test]
    fn failed_second_game_page_keeps_fresh_rows_and_retries_the_cursor() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (generation, _) = state.begin_games(request());
        assert!(state.apply_games_update(generation, FindGamesUpdate::Hits(vec![row(1)])));
        assert!(state.apply_games_update(
            generation,
            FindGamesUpdate::Finished(Ok(super::super::describe_game::FindGamesResult {
                total: Some(2),
                returned: 1,
                next: Some(GameCursor {
                    sort_key: 1,
                    id: GameId(1),
                }),
            }))
        ));
        assert!(!state.is_stale());
        let (page_generation, page_request) = state.begin_next_games_page().expect("page two");
        assert_eq!(page_request.after.map(|cursor| cursor.id), Some(GameId(1)));
        assert!(state.apply_games_update(
            page_generation,
            FindGamesUpdate::Finished(Err(FindGamesError::Cancelled))
        ));
        assert!(state.error().is_some());
        assert!(!state.is_stale());
        assert_eq!(state.loaded_rows(), 1);
        assert!(!state.has_more_games());
        let retried = state.begin_next_games_page().expect("retry cursor");
        assert_eq!(retried.0, generation);
        assert!(state.loading());
        assert!(state.error().is_none());
        assert_eq!(state.loaded_rows(), 1);
    }

    #[test]
    fn list_search_waits_keeps_old_rows_and_keeps_selection_by_name() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (generation, first) = state.begin_players(ListPlayersRequest::new(PathBuf::new()));
        assert_eq!(first.database, Path::new("/tmp/a.duckdb"));
        assert!(state.apply_players_page(
            generation,
            Ok(PlayerPage {
                rows: vec![
                    PlayerRow {
                        name: "Alice".into(),
                        highest_rating: Some(2500),
                        games: 2,
                    },
                    PlayerRow {
                        name: "Bob".into(),
                        highest_rating: Some(2400),
                        games: 1,
                    },
                ],
                total: 10,
                next: Some(crate::find_games::PlayerCursor {
                    sort_key: 2400,
                    name: "Bob".into(),
                }),
            })
        ));
        assert!(state.has_more_players());
        assert_eq!(
            state.select_player("Alice").map(|row| row.name.as_str()),
            Some("Alice")
        );
        let started = Instant::now();
        let mut typed = ListPlayersRequest::new(PathBuf::new());
        typed.text = Some("bo".into());
        state.schedule_players_search(typed, started);
        assert_eq!(
            state
                .player_request()
                .and_then(|request| request.text.as_deref()),
            Some("bo")
        );
        assert_eq!(state.players().len(), 2, "old rows stay while typing");
        assert_eq!(
            state.next_players_search_deadline(),
            Some(started + FILTER_DELAY)
        );
        assert_eq!(
            state.take_due_players_search(started + Duration::from_millis(199)),
            None
        );
        let due = state
            .take_due_players_search(started + FILTER_DELAY)
            .expect("due search");
        assert_eq!(due.text.as_deref(), Some("bo"));
        state.schedule_players_search(due.clone(), started);
        let submitted = state.submit_players_search(due.clone());
        assert_eq!(submitted.text.as_deref(), Some("bo"));
        assert_eq!(state.next_players_search_deadline(), None);
        let (next_generation, _) = state.begin_players(due);
        assert!(state.players_loading());
        assert_eq!(state.players().len(), 2, "old rows stay until the new page");
        assert!(!state.has_more_players());
        assert!(state.apply_players_page(
            next_generation,
            Ok(PlayerPage {
                rows: vec![
                    PlayerRow {
                        name: "Bob".into(),
                        highest_rating: Some(2400),
                        games: 1,
                    },
                    PlayerRow {
                        name: "Alice".into(),
                        highest_rating: Some(2500),
                        games: 2,
                    },
                ],
                total: 10,
                next: Some(crate::find_games::PlayerCursor {
                    sort_key: 2400,
                    name: "Bob".into(),
                }),
            })
        ));
        assert_eq!(
            state.selected_player().map(|row| row.name.as_str()),
            Some("Alice")
        );
        assert_eq!(
            state.selected_player().map(|_| state.players().len()),
            Some(2)
        );
        assert_eq!(
            state.players().iter().position(|row| row.name == "Alice"),
            Some(1)
        );
        let (page_generation, _) = state.begin_next_players_page().expect("second page");
        state.apply_players_page(page_generation, Err(FindGamesError::Cancelled));
        assert!(!state.has_more_players());
        state.dismiss_list_error();
        assert!(state.players_error().is_none());
    }

    #[test]
    fn tournament_searches_share_the_same_debounce_and_error_rules() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let started = Instant::now();
        let mut typed = ListTournamentsRequest::new(PathBuf::new());
        typed.text = Some("tata".into());
        state.schedule_tournaments_search(typed.clone(), started);
        assert_eq!(
            state.next_tournaments_search_deadline(),
            Some(started + FILTER_DELAY)
        );
        state.cancel_pending_tournaments_search();
        assert_eq!(state.next_tournaments_search_deadline(), None);
        state.schedule_tournaments_search(typed, started);
        let due = state
            .take_due_tournaments_search(started + FILTER_DELAY)
            .expect("due tournament");
        state.schedule_tournaments_search(due.clone(), started);
        let submitted = state.submit_tournaments_search(due.clone());
        assert_eq!(submitted.text.as_deref(), Some("tata"));
        assert_eq!(state.next_tournaments_search_deadline(), None);
        let (generation, _) = state.begin_tournaments(due);
        assert!(state.apply_tournaments_page(
            generation,
            Ok(TournamentPage {
                rows: vec![
                    TournamentRow {
                        name: "Tata Steel".into(),
                        games: 10,
                    },
                    TournamentRow {
                        name: "Wijk aan Zee".into(),
                        games: 8,
                    },
                ],
                total: 10,
                next: Some(crate::find_games::TournamentCursor {
                    sort_key: 8,
                    name: "Wijk aan Zee".into(),
                }),
            })
        ));
        assert!(state.has_more_tournaments());
        assert_eq!(
            state
                .select_tournament("Tata Steel")
                .map(|row| row.name.as_str()),
            Some("Tata Steel")
        );
        let (generation, _) = state.begin_next_tournaments_page().expect("next page");
        assert!(state.apply_tournaments_page(generation, Err(FindGamesError::Cancelled)));
        assert!(state.tournaments_error().is_some());
        assert!(!state.has_more_tournaments());
        assert_eq!(
            state.selected_tournament().map(|row| row.name.as_str()),
            Some("Tata Steel")
        );
    }

    #[test]
    fn stale_updates_are_ignored_oversized_hits_trim_and_list_errors_keep_old_rows() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (old, _) = state.begin_games(request());
        let (new, _) = state.begin_games(request());
        assert!(
            !state.apply_games_update(old, FindGamesUpdate::Progress(FindGamesProgress::default()))
        );
        assert!(!state.apply_games_update(old, FindGamesUpdate::Count(4)));
        assert!(!state.apply_games_update(
            old,
            FindGamesUpdate::Finished(Ok(super::super::describe_game::FindGamesResult::default()))
        ));
        let rows: Vec<GameRow> = (0..(MAX_LOADED_ROWS as u64 + 3)).map(row).collect();
        assert!(state.apply_games_update(new, FindGamesUpdate::Hits(rows)));
        assert_eq!(state.loaded_rows(), MAX_LOADED_ROWS);

        let (generation, _) = state.begin_players(ListPlayersRequest::new(PathBuf::new()));
        assert!(state.apply_players_page(
            generation,
            Ok(PlayerPage {
                rows: vec![PlayerRow {
                    name: "Old".into(),
                    highest_rating: None,
                    games: 1,
                }],
                total: 2,
                next: None,
            })
        ));
        assert!(state.select_player("missing").is_none());
        assert!(state.select_tournament("missing").is_none());
        let scheduled =
            state.schedule_players_search(ListPlayersRequest::new(PathBuf::new()), Instant::now());
        state.cancel_pending_players_search();
        assert_eq!(state.next_players_search_deadline(), None);
        let _ = scheduled;
        let (next_generation, _) = state.begin_players(ListPlayersRequest::new(PathBuf::new()));
        assert!(state.apply_players_page(next_generation, Err(FindGamesError::Cancelled)));
        assert!(state.players_error().is_some());
        assert_eq!(
            state.players().first().map(|row| row.name.as_str()),
            Some("Old")
        );
    }
}
