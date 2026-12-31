//! Player and tournament list actions on the find-games state.

use std::time::Instant;

use super::FindGamesState;
use crate::find_games::describe_lists::{
    ListPlayersRequest, ListTournamentsRequest, PlayerPage, PlayerRow, TournamentPage,
    TournamentRow,
};
use crate::find_games::error::FindGamesError;

impl FindGamesState {
    /// Players for the player tab.
    pub fn players(&self) -> &[PlayerRow] {
        self.players.rows()
    }

    /// Total matching players.
    pub fn player_total(&self) -> Option<u64> {
        self.players.total()
    }

    /// Player request.
    pub fn player_request(&self) -> Option<&ListPlayersRequest> {
        self.players.has_request().then_some(self.players.request())
    }

    /// Whether the player list is loading.
    pub fn players_loading(&self) -> bool {
        self.players.loading()
    }

    /// Whether another player page may be requested now.
    pub fn has_more_players(&self) -> bool {
        self.players.has_more()
    }

    /// Player list error.
    pub fn players_error(&self) -> Option<&FindGamesError> {
        self.players.error()
    }

    /// Selected player row.
    pub fn selected_player(&self) -> Option<&PlayerRow> {
        self.players.selected_row()
    }

    /// Selects a player row by name.
    pub fn select_player(&mut self, name: &str) -> Option<&PlayerRow> {
        if self.players.select_key(&name.to_owned()) {
            self.players.selected_row()
        } else {
            None
        }
    }

    /// Records a typed player search and schedules it for the flow's delay.
    pub fn schedule_players_search(
        &mut self,
        request: ListPlayersRequest,
        now: Instant,
    ) -> ListPlayersRequest {
        self.players.schedule(request, &self.database, now)
    }

    /// Applies a player search immediately.
    pub fn submit_players_search(&mut self, request: ListPlayersRequest) -> ListPlayersRequest {
        self.players.submit(request, &self.database)
    }

    /// When the pending player search becomes due.
    pub fn next_players_search_deadline(&self) -> Option<Instant> {
        self.players.next_deadline()
    }

    /// Returns the pending player search once its deadline has passed.
    pub fn take_due_players_search(&mut self, now: Instant) -> Option<ListPlayersRequest> {
        self.players.take_due(now)
    }

    /// Drops a pending player search without starting a job.
    pub fn cancel_pending_players_search(&mut self) {
        self.players.cancel_pending();
    }

    /// Starts a fresh player list request.
    pub fn begin_players(&mut self, request: ListPlayersRequest) -> (u64, ListPlayersRequest) {
        self.players.begin(request, &self.database)
    }

    /// Counts the player searches, so rows of another search can be told apart.
    pub fn players_generation(&self) -> u64 {
        self.players.generation()
    }

    /// Starts the next player page.
    pub fn begin_next_players_page(&mut self) -> Option<(u64, ListPlayersRequest)> {
        self.players.begin_next()
    }

    /// Applies a player page result.
    pub fn apply_players_page(
        &mut self,
        generation: u64,
        result: Result<PlayerPage, FindGamesError>,
    ) -> bool {
        self.players.apply_page(
            generation,
            result.map(|page| (page.rows, page.total, page.next)),
        )
    }

    /// Tournaments for the tournament tab.
    pub fn tournaments(&self) -> &[TournamentRow] {
        self.tournaments.rows()
    }

    /// Total matching tournaments.
    pub fn tournament_total(&self) -> Option<u64> {
        self.tournaments.total()
    }

    /// Tournament request.
    pub fn tournament_request(&self) -> Option<&ListTournamentsRequest> {
        self.tournaments
            .has_request()
            .then(|| self.tournaments.request())
    }

    /// Whether the tournament list is loading.
    pub fn tournaments_loading(&self) -> bool {
        self.tournaments.loading()
    }

    /// Whether another tournament page may be requested now.
    pub fn has_more_tournaments(&self) -> bool {
        self.tournaments.has_more()
    }

    /// Tournament list error.
    pub fn tournaments_error(&self) -> Option<&FindGamesError> {
        self.tournaments.error()
    }

    /// Selected tournament row.
    pub fn selected_tournament(&self) -> Option<&TournamentRow> {
        self.tournaments.selected_row()
    }

    /// Selects a tournament row by name.
    pub fn select_tournament(&mut self, name: &str) -> Option<&TournamentRow> {
        if self.tournaments.select_key(&name.to_owned()) {
            self.tournaments.selected_row()
        } else {
            None
        }
    }

    /// Records a typed tournament search and schedules it for the flow's delay.
    pub fn schedule_tournaments_search(
        &mut self,
        request: ListTournamentsRequest,
        now: Instant,
    ) -> ListTournamentsRequest {
        self.tournaments.schedule(request, &self.database, now)
    }

    /// Applies a tournament search immediately.
    pub fn submit_tournaments_search(
        &mut self,
        request: ListTournamentsRequest,
    ) -> ListTournamentsRequest {
        self.tournaments.submit(request, &self.database)
    }

    /// When the pending tournament search becomes due.
    pub fn next_tournaments_search_deadline(&self) -> Option<Instant> {
        self.tournaments.next_deadline()
    }

    /// Returns the pending tournament search once its deadline has passed.
    pub fn take_due_tournaments_search(&mut self, now: Instant) -> Option<ListTournamentsRequest> {
        self.tournaments.take_due(now)
    }

    /// Drops a pending tournament search without starting a job.
    pub fn cancel_pending_tournaments_search(&mut self) {
        self.tournaments.cancel_pending();
    }

    /// Starts a fresh tournament list request.
    pub fn begin_tournaments(
        &mut self,
        request: ListTournamentsRequest,
    ) -> (u64, ListTournamentsRequest) {
        self.tournaments.begin(request, &self.database)
    }

    /// Counts the tournament searches, so rows of another search can be told apart.
    pub fn tournaments_generation(&self) -> u64 {
        self.tournaments.generation()
    }

    /// Starts the next tournament page.
    pub fn begin_next_tournaments_page(&mut self) -> Option<(u64, ListTournamentsRequest)> {
        self.tournaments.begin_next()
    }

    /// Applies a tournament page result.
    pub fn apply_tournaments_page(
        &mut self,
        generation: u64,
        result: Result<TournamentPage, FindGamesError>,
    ) -> bool {
        self.tournaments.apply_page(
            generation,
            result.map(|page| (page.rows, page.total, page.next)),
        )
    }
}
