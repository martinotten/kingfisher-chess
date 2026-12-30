//! Search and browse games, players and tournaments in one database.

#![allow(
    clippy::cognitive_complexity,
    clippy::excessive_nesting,
    clippy::large_enum_variant,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the database page renders its filter bar, chips and virtual lists together"
)]

mod create_view;
mod describe_chips;
mod parse_filters;
mod press_keys;
mod refresh_view;
mod render_filters;
mod render_games;
mod render_header;
mod render_lists;
mod render_page;
mod render_progress;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::{App, Entity, FocusHandle, ListState};
use kingfisher_app::find_games::{
    FindGamesRequest, FindGamesState, FindGamesTab, GameId, GameSort, PlayerSort, SortDirection,
    TournamentSort,
};

use crate::enter_text::TextInputView;

/// Closure that reads the search state from its owner.
pub(crate) type FindGamesReader = Rc<dyn Fn(&App) -> Option<FindGamesState>>;

/// Read access from the view to the app flow's search state.
pub struct FindGamesAccess {
    read: FindGamesReader,
}

impl FindGamesAccess {
    /// Creates an access from a reader closure.
    pub fn new(read: impl Fn(&App) -> Option<FindGamesState> + 'static) -> Self {
        Self {
            read: Rc::new(read),
        }
    }

    pub(super) fn read(&self, cx: &App) -> Option<FindGamesState> {
        (self.read)(cx)
    }
}

/// Events the search view reports to its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum FindGamesEvent {
    /// Switch between Games, Players and Tournaments.
    Tab(FindGamesTab),
    /// Start a fresh query, cancelling the running one.
    Query(FindGamesRequest),
    /// Ask for the next game page.
    LoadMore,
    /// Select a game row by its stable id.
    Select(GameId),
    /// Open a game from the list.
    OpenGame(GameId),
    /// Sort the game table.
    Sort(GameSort, SortDirection),
    /// Change the player-list search text.
    PlayerSearch(String),
    /// Change the tournament-list search text.
    TournamentSearch(String),
    /// Sort the player table.
    SortPlayers(PlayerSort, SortDirection),
    /// Sort the tournament table.
    SortTournaments(TournamentSort, SortDirection),
    /// Load the next player page.
    LoadMorePlayers,
    /// Load the next tournament page.
    LoadMoreTournaments,
    /// Select a player row.
    SelectPlayer(usize),
    /// Select a tournament row.
    SelectTournament(usize),
    /// Clicking a player narrows the game search to that Player.
    FilterByPlayer(String),
    /// Clicking a tournament narrows the game search to that event.
    FilterByTournament(String),
    /// Cancel the running search.
    Cancel,
    /// Dismiss the current error notice.
    DismissError,
}

pub(super) type EventHandler = Rc<dyn Fn(FindGamesEvent, &mut App)>;

const ROW_HEIGHT: f32 = 34.0;
const LIST_PAGE_STEP: usize = 10;

/// Filter field edited by a text input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FilterField {
    Player,
    MinElo,
    MaxElo,
    DateFrom,
    DateTo,
    Event,
    Text,
    Condition,
}

/// The page view for finding and browsing database games.
pub struct FindGamesView {
    access: FindGamesAccess,
    state: Option<FindGamesState>,
    handler: Option<EventHandler>,
    player_input: Entity<TextInputView>,
    min_elo_input: Entity<TextInputView>,
    max_elo_input: Entity<TextInputView>,
    date_from_input: Entity<TextInputView>,
    date_to_input: Entity<TextInputView>,
    event_input: Entity<TextInputView>,
    text_input: Entity<TextInputView>,
    condition_input: Entity<TextInputView>,
    players_search: Entity<TextInputView>,
    tournaments_search: Entity<TextInputView>,
    list_state: ListState,
    players_list: ListState,
    tournaments_list: ListState,
    rows_len: usize,
    players_len: usize,
    tournaments_len: usize,
    last_load_more: usize,
    last_load_players: usize,
    last_load_tournaments: usize,
    last_generation: u64,
    list_focus: FocusHandle,
    players_focus: FocusHandle,
    tournaments_focus: FocusHandle,
    selected_player: Option<usize>,
    selected_tournament: Option<usize>,
}
