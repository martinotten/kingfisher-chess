//! Window-independent state of the database search views.

use std::collections::VecDeque;
use std::path::PathBuf;

use crate::filter_games::GameFilter;

use super::describe_game::{
    FindGamesProgress, FindGamesRequest, GameCursor, GameId, GameOrder, GameRow,
};
use super::describe_lists::{
    ListPlayersRequest, ListTournamentsRequest, PlayerCursor, PlayerRow, TournamentCursor,
    TournamentRow,
};
use super::error::FindGamesError;
use super::report_update::FindGamesUpdate;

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

/// Bounded number of game rows retained by the view state.
pub const MAX_LOADED_ROWS: usize = 5_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct PlayerListState {
    request: Option<ListPlayersRequest>,
    rows: Vec<PlayerRow>,
    total: Option<u64>,
    next: Option<PlayerCursor>,
    loading: bool,
    error: Option<FindGamesError>,
    generation: u64,
    selected: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct TournamentListState {
    request: Option<ListTournamentsRequest>,
    rows: Vec<TournamentRow>,
    total: Option<u64>,
    next: Option<TournamentCursor>,
    loading: bool,
    error: Option<FindGamesError>,
    generation: u64,
    selected: Option<usize>,
}

/// Everything the find-games view displays, owned by the app flow.
#[derive(Clone, Debug)]
pub struct FindGamesState {
    database: PathBuf,
    tab: FindGamesTab,
    request: FindGamesRequest,
    rows: VecDeque<GameRow>,
    evicted_rows: usize,
    total: Option<u64>,
    next: Option<GameCursor>,
    loading: bool,
    progress: Option<FindGamesProgress>,
    error: Option<FindGamesError>,
    stale: bool,
    generation: u64,
    selected: Option<usize>,
    players: PlayerListState,
    tournaments: TournamentListState,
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
            rows: VecDeque::new(),
            evicted_rows: 0,
            total: None,
            next: None,
            loading: false,
            progress: None,
            error: None,
            stale: false,
            generation: 0,
            selected: None,
            players: PlayerListState::default(),
            tournaments: TournamentListState::default(),
        }
    }

    /// Database path.
    pub fn database(&self) -> &std::path::Path {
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

    /// Loaded game rows, oldest first when the bound was reached.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = &GameRow> + DoubleEndedIterator {
        self.rows.iter()
    }

    /// Number of rows evicted from the front to keep memory bounded.
    pub fn evicted_rows(&self) -> usize {
        self.evicted_rows
    }

    /// Total matching games once known.
    pub fn total(&self) -> Option<u64> {
        self.total
    }

    /// Whether another game page is available.
    pub fn has_more_games(&self) -> bool {
        self.next.is_some()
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

    /// Whether the shown rows belong to an older query.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// Current search generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Selected game row, if any.
    pub fn selected(&self) -> Option<usize> {
        self.selected.filter(|index| *index < self.rows.len())
    }

    /// Selected game id, if any.
    pub fn selected_game(&self) -> Option<GameId> {
        self.selected()
            .and_then(|index| self.rows.get(index))
            .map(|row| row.id)
    }

    /// Selects a game row and returns its id.
    pub fn select(&mut self, index: usize) -> Option<GameId> {
        let id = self.rows.get(index)?.id;
        self.selected = Some(index);
        Some(id)
    }

    /// Selects a game row by id.
    pub fn select_game(&mut self, id: GameId) -> bool {
        if let Some(index) = self.rows.iter().position(|row| row.id == id) {
            self.selected = Some(index);
            true
        } else {
            false
        }
    }

    /// Clears the selection.
    pub fn clear_selection(&mut self) {
        self.selected = None;
    }

    /// Starts a fresh first-page query, invalidating all older updates.
    pub fn begin_games(&mut self, mut request: FindGamesRequest) -> (u64, FindGamesRequest) {
        request.database = self.database.clone();
        request.after = None;
        self.request = request;
        self.generation = self.generation.wrapping_add(1);
        self.rows.clear();
        self.evicted_rows = 0;
        self.total = None;
        self.next = None;
        self.loading = true;
        self.progress = None;
        self.error = None;
        self.stale = false;
        self.selected = None;
        (self.generation, self.request.clone())
    }

    /// Starts the next page of the current query when one can be requested.
    pub fn begin_next_games_page(&mut self) -> Option<(u64, FindGamesRequest)> {
        if self.loading {
            return None;
        }
        let cursor = self.next?;
        self.loading = true;
        self.error = None;
        let mut request = self.request.clone();
        request.after = Some(cursor);
        Some((self.generation, request))
    }

    /// Applies one update from the game query job. Returns whether it belonged to the current query.
    pub fn apply_games_update(&mut self, generation: u64, update: FindGamesUpdate) -> bool {
        if generation != self.generation {
            return false;
        }
        match update {
            FindGamesUpdate::Hits(rows) => {
                self.rows.extend(rows);
                while self.rows.len() > MAX_LOADED_ROWS {
                    self.evict_oldest();
                }
                if self.rows.len() <= self.selected.unwrap_or(0) {
                    self.selected = None;
                }
            }
            FindGamesUpdate::Progress(progress) => self.progress = Some(progress),
            FindGamesUpdate::Count(total) => self.total = Some(total),
            FindGamesUpdate::Finished(result) => {
                self.loading = false;
                self.progress = None;
                match result {
                    Ok(result) => {
                        self.total = result.total.or(self.total);
                        self.next = result.next;
                    }
                    Err(error) => {
                        self.error = Some(error);
                        self.stale = true;
                    }
                }
            }
        }
        true
    }

    fn evict_oldest(&mut self) {
        self.rows.pop_front();
        self.evicted_rows += 1;
        if let Some(selected) = self.selected.as_mut() {
            *selected = selected.saturating_sub(1);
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

    /// Clears a list tab error.
    pub fn dismiss_list_error(&mut self) {
        self.players.error = None;
        self.tournaments.error = None;
    }

    /// Players for the player tab.
    pub fn players(&self) -> &[PlayerRow] {
        &self.players.rows
    }

    /// Total matching players.
    pub fn player_total(&self) -> Option<u64> {
        self.players.total
    }

    /// Player request.
    pub fn player_request(&self) -> Option<&ListPlayersRequest> {
        self.players.request.as_ref()
    }

    /// Whether the player list is loading.
    pub fn players_loading(&self) -> bool {
        self.players.loading
    }

    /// Player list error.
    pub fn players_error(&self) -> Option<&FindGamesError> {
        self.players.error.as_ref()
    }

    /// Selected player row.
    pub fn selected_player(&self) -> Option<&PlayerRow> {
        self.players
            .selected
            .and_then(|index| self.players.rows.get(index))
    }

    /// Selects a player row.
    pub fn select_player(&mut self, index: usize) -> Option<&PlayerRow> {
        if index < self.players.rows.len() {
            self.players.selected = Some(index);
            self.players.rows.get(index)
        } else {
            None
        }
    }

    /// Starts a fresh player list request.
    pub fn begin_players(&mut self, mut request: ListPlayersRequest) -> (u64, ListPlayersRequest) {
        request.database = self.database.clone();
        request.after = None;
        self.players.request = Some(request.clone());
        self.players.generation = self.players.generation.wrapping_add(1);
        self.players.rows.clear();
        self.players.total = None;
        self.players.next = None;
        self.players.loading = true;
        self.players.error = None;
        self.players.selected = None;
        (self.players.generation, request)
    }

    /// Starts the next player page.
    pub fn begin_next_players_page(&mut self) -> Option<(u64, ListPlayersRequest)> {
        if self.players.loading {
            return None;
        }
        let cursor = self.players.next.clone()?;
        self.players.loading = true;
        self.players.error = None;
        let mut request = self.players.request.clone()?;
        request.after = Some(cursor);
        Some((self.players.generation, request))
    }

    /// Applies a player page result.
    pub fn apply_players_page(
        &mut self,
        generation: u64,
        result: Result<super::describe_lists::PlayerPage, FindGamesError>,
    ) -> bool {
        if generation != self.players.generation {
            return false;
        }
        self.players.loading = false;
        match result {
            Ok(page) => {
                self.players.rows.extend(page.rows);
                self.players.total = Some(page.total);
                self.players.next = page.next;
            }
            Err(error) => self.players.error = Some(error),
        }
        true
    }

    /// Tournaments for the tournament tab.
    pub fn tournaments(&self) -> &[TournamentRow] {
        &self.tournaments.rows
    }

    /// Total matching tournaments.
    pub fn tournament_total(&self) -> Option<u64> {
        self.tournaments.total
    }

    /// Tournament request.
    pub fn tournament_request(&self) -> Option<&ListTournamentsRequest> {
        self.tournaments.request.as_ref()
    }

    /// Whether the tournament list is loading.
    pub fn tournaments_loading(&self) -> bool {
        self.tournaments.loading
    }

    /// Tournament list error.
    pub fn tournaments_error(&self) -> Option<&FindGamesError> {
        self.tournaments.error.as_ref()
    }

    /// Selected tournament row.
    pub fn selected_tournament(&self) -> Option<&TournamentRow> {
        self.tournaments
            .selected
            .and_then(|index| self.tournaments.rows.get(index))
    }

    /// Selects a tournament row.
    pub fn select_tournament(&mut self, index: usize) -> Option<&TournamentRow> {
        if index < self.tournaments.rows.len() {
            self.tournaments.selected = Some(index);
            self.tournaments.rows.get(index)
        } else {
            None
        }
    }

    /// Starts a fresh tournament list request.
    pub fn begin_tournaments(
        &mut self,
        mut request: ListTournamentsRequest,
    ) -> (u64, ListTournamentsRequest) {
        request.database = self.database.clone();
        request.after = None;
        self.tournaments.request = Some(request.clone());
        self.tournaments.generation = self.tournaments.generation.wrapping_add(1);
        self.tournaments.rows.clear();
        self.tournaments.total = None;
        self.tournaments.next = None;
        self.tournaments.loading = true;
        self.tournaments.error = None;
        self.tournaments.selected = None;
        (self.tournaments.generation, request)
    }

    /// Starts the next tournament page.
    pub fn begin_next_tournaments_page(&mut self) -> Option<(u64, ListTournamentsRequest)> {
        if self.tournaments.loading {
            return None;
        }
        let cursor = self.tournaments.next.clone()?;
        self.tournaments.loading = true;
        self.tournaments.error = None;
        let mut request = self.tournaments.request.clone()?;
        request.after = Some(cursor);
        Some((self.tournaments.generation, request))
    }

    /// Applies a tournament page result.
    pub fn apply_tournaments_page(
        &mut self,
        generation: u64,
        result: Result<super::describe_lists::TournamentPage, FindGamesError>,
    ) -> bool {
        if generation != self.tournaments.generation {
            return false;
        }
        self.tournaments.loading = false;
        match result {
            Ok(page) => {
                self.tournaments.rows.extend(page.rows);
                self.tournaments.total = Some(page.total);
                self.tournaments.next = page.next;
            }
            Err(error) => self.tournaments.error = Some(error),
        }
        true
    }
}

#[cfg(test)]
#[allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "state tests exercise several transitions in sequence"
)]
mod tests {
    use super::*;
    use crate::find_games::report_update::FindGamesUpdate;
    use crate::find_games::{GameSort, SortDirection};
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
    fn new_query_cancels_old_generation_and_late_updates_are_dropped() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (old_generation, _) = state.begin_games(request());
        let mut second = request();
        second.order = GameOrder {
            sort: GameSort::Date,
            direction: SortDirection::Ascending,
        };
        let (new_generation, _) = state.begin_games(second);
        assert_ne!(old_generation, new_generation);
        assert!(!state.apply_games_update(old_generation, FindGamesUpdate::Hits(vec![row(1)])));
        assert!(!state.apply_games_update(old_generation, FindGamesUpdate::Count(44)));
        assert!(state.rows().len() == 0);
        assert_eq!(state.total(), None);

        assert!(
            state.apply_games_update(new_generation, FindGamesUpdate::Hits(vec![row(9), row(8)]))
        );
        assert!(state.apply_games_update(new_generation, FindGamesUpdate::Count(44)));
        assert!(state.apply_games_update(
            new_generation,
            FindGamesUpdate::Finished(Ok(super::super::describe_game::FindGamesResult {
                total: Some(44),
                returned: 2,
                next: Some(GameCursor {
                    sort_key: 8,
                    id: GameId(8),
                }),
            }))
        ));
        assert_eq!(state.total(), Some(44));
        assert!(!state.loading());
        assert_eq!(
            state.rows().map(|row| row.id).collect::<Vec<_>>(),
            [GameId(9), GameId(8)]
        );
    }

    #[test]
    fn pages_are_requested_from_the_cursor_and_ignored_after_a_new_query() {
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
        assert_eq!(state.rows().len(), 0);
        assert_eq!(fresh, generation.wrapping_add(1));
    }

    #[test]
    fn loaded_rows_stay_bounded_and_selection_follows_the_window() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let (generation, _) = state.begin_games(request());
        let many: Vec<GameRow> = (0..MAX_LOADED_ROWS as u64 + 3)
            .map(|index| row(index + 1))
            .collect();
        state.apply_games_update(generation, FindGamesUpdate::Hits(many));
        assert_eq!(state.rows().len(), MAX_LOADED_ROWS);
        assert_eq!(state.evicted_rows(), 3);
        assert_eq!(state.rows().next().map(|row| row.id), Some(GameId(4)));
        assert!(state.select_game(GameId(MAX_LOADED_ROWS as u64 + 3)));
        assert_eq!(
            state.selected_game(),
            Some(GameId(MAX_LOADED_ROWS as u64 + 3))
        );
        state.apply_games_update(
            generation,
            FindGamesUpdate::Hits(vec![row(MAX_LOADED_ROWS as u64 + 4)]),
        );
        assert_eq!(state.rows().len(), MAX_LOADED_ROWS);
    }

    #[test]
    fn list_pages_filter_out_stale_results_and_cancel_existing_work() {
        let mut state = FindGamesState::new(PathBuf::from("/tmp/a.duckdb"));
        let player_request = ListPlayersRequest::new(PathBuf::from("/ignored.duckdb"));
        let (old, first) = state.begin_players(player_request);
        assert_eq!(first.database, Path::new("/tmp/a.duckdb"));
        let (new, _) = state.begin_players(ListPlayersRequest::new(PathBuf::new()));
        assert_ne!(old, new);
        assert!(!state.apply_players_page(
            old,
            Ok(super::super::describe_lists::PlayerPage {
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
            Ok(super::super::describe_lists::PlayerPage {
                rows: vec![PlayerRow {
                    name: "New".into(),
                    highest_rating: Some(2500),
                    games: 3,
                }],
                total: 1,
                next: Some(PlayerCursor {
                    sort_key: 2500,
                    name: "New".into(),
                }),
            }),
        ));
        assert_eq!(state.player_total(), Some(1));
        assert_eq!(
            state.select_player(0).map(|row| row.name.as_str()),
            Some("New")
        );
        let (page_gen, next) = state.begin_next_players_page().unwrap();
        assert_eq!(page_gen, new);
        assert_eq!(next.after.map(|cursor| cursor.name), Some("New".into()));

        let tournament_request = ListTournamentsRequest::new(PathBuf::new());
        let (tour_gen, _) = state.begin_tournaments(tournament_request);
        assert!(state.apply_tournaments_page(
            tour_gen,
            Ok(super::super::describe_lists::TournamentPage {
                rows: vec![TournamentRow {
                    name: "Tata".into(),
                    games: 5,
                }],
                total: 1,
                next: Some(TournamentCursor {
                    sort_key: 5,
                    name: "Tata".into(),
                }),
            }),
        ));
        assert_eq!(state.tournament_total(), Some(1));
        let (tour_page_gen, next) = state.begin_next_tournaments_page().unwrap();
        assert_eq!(tour_page_gen, tour_gen);
        assert_eq!(next.after.map(|cursor| cursor.name), Some("Tata".into()));
    }
}
