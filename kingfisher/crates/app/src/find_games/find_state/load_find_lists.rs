//! Player and tournament list actions on the find-games state.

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
        self.players.request()
    }

    /// Whether the player list is loading.
    pub fn players_loading(&self) -> bool {
        self.players.loading()
    }

    /// Player list error.
    pub fn players_error(&self) -> Option<&FindGamesError> {
        self.players.error()
    }

    /// Selected player row.
    pub fn selected_player(&self) -> Option<&PlayerRow> {
        self.players
            .selected()
            .and_then(|index| self.players.rows().get(index))
    }

    /// Selects a player row.
    pub fn select_player(&mut self, index: usize) -> Option<&PlayerRow> {
        self.players.select(index)
    }

    /// Starts a fresh player list request.
    pub fn begin_players(&mut self, request: ListPlayersRequest) -> (u64, ListPlayersRequest) {
        self.players.begin(request, &self.database)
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
        self.tournaments.request()
    }

    /// Whether the tournament list is loading.
    pub fn tournaments_loading(&self) -> bool {
        self.tournaments.loading()
    }

    /// Tournament list error.
    pub fn tournaments_error(&self) -> Option<&FindGamesError> {
        self.tournaments.error()
    }

    /// Selected tournament row.
    pub fn selected_tournament(&self) -> Option<&TournamentRow> {
        self.tournaments
            .selected()
            .and_then(|index| self.tournaments.rows().get(index))
    }

    /// Selects a tournament row.
    pub fn select_tournament(&mut self, index: usize) -> Option<&TournamentRow> {
        self.tournaments.select(index)
    }

    /// Starts a fresh tournament list request.
    pub fn begin_tournaments(
        &mut self,
        request: ListTournamentsRequest,
    ) -> (u64, ListTournamentsRequest) {
        self.tournaments.begin(request, &self.database)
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
