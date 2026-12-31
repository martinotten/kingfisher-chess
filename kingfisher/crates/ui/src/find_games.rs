//! Search and browse games, players and tournaments in one database.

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
mod render_table;
mod translate_errors;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Entity, FocusHandle, ListState};
use kingfisher_app::filter_games::{BoardCondition, GameFilter};
use kingfisher_app::find_games::{
    FindGamesRequest, FindGamesState, FindGamesTab, GameId, GameSort, PlayerSort, PositionMatch,
    SortDirection, TournamentSort,
};
use kingfisher_domain::game_tree::Outcome;

use crate::apply_theme::Select;
use crate::enter_text::TextInputView;
use crate::navigate_rows::ShownRows;
use crate::translate_text::Language;

/// Closure that reads the search state from its owner.
pub(crate) type FindGamesReader = Rc<dyn Fn(&App) -> Option<Arc<FindGamesState>>>;

/// Read access from the view to the app flow's search state.
pub struct FindGamesAccess {
    read: FindGamesReader,
}

impl FindGamesAccess {
    /// Creates an access from a reader closure.
    pub fn new(read: impl Fn(&App) -> Option<Arc<FindGamesState>> + 'static) -> Self {
        Self {
            read: Rc::new(read),
        }
    }

    pub(super) fn read(&self, cx: &App) -> Option<Arc<FindGamesState>> {
        (self.read)(cx)
    }
}

/// Events the search view reports to its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum FindGamesEvent {
    /// Return to the database catalogue.
    Back,
    /// Switch between Games, Players and Tournaments.
    Tab(FindGamesTab),
    /// A typed filter draft changed and waits for the flow's debounce.
    FilterEdited(FindGamesRequest),
    /// Run a filter immediately, for Enter and discrete choices.
    Query(FindGamesRequest),
    /// Retry the failed search.
    Retry,
    /// Retry the failed player list search.
    RetryPlayers,
    /// Retry the failed tournament list search.
    RetryTournaments,
    /// Use the position currently shown on the board.
    UseBoardPosition(PositionMatch),
    /// Ask for the next game page.
    LoadMore,
    /// Select a game row by its stable id.
    Select(GameId),
    /// Open a game from the list.
    OpenGame(GameId),
    /// Ask before deleting a game from the database.
    AskDelete(GameId),
    /// Ask for a file and export every found game.
    ExportFound,
    /// Ask for a database and copy every found game into it.
    CopyFound,
    /// Ask before deleting every found game.
    AskDeleteFound,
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
    /// Select a player row by name.
    SelectPlayer(String),
    /// Select a tournament row by name.
    SelectTournament(String),
    /// Clicking a player narrows the game search to that Player.
    FilterByPlayer(String),
    /// Clicking a tournament narrows the game search to that event.
    FilterByTournament(String),
    /// Cancel the running search.
    Cancel,
    /// Dismiss the current error notice.
    DismissError,
}

/// Translates a find-games failure for workspace notices.
pub(crate) fn error_problem(
    language: Language,
    error: &kingfisher_app::find_games::FindGamesError,
) -> crate::report_problem::Problem {
    translate_errors::error_problem(language, error)
}

pub(super) type EventHandler = Rc<dyn Fn(FindGamesEvent, &mut App)>;

const ROW_HEIGHT: f32 = 34.0;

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

/// Filter values last synchronized between the flow and the text fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FilterKey {
    database: PathBuf,
    filter: GameFilter,
    condition: Option<BoardCondition>,
}

impl FilterKey {
    pub(super) fn new(database: &std::path::Path, request: &FindGamesRequest) -> Self {
        Self {
            database: database.to_path_buf(),
            filter: request.filter.clone(),
            condition: request.condition.clone(),
        }
    }
}

/// The page view for finding and browsing database games.
pub struct FindGamesView {
    access: FindGamesAccess,
    state: Option<Arc<FindGamesState>>,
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
    result_select: Entity<Select>,
    position_select: Entity<Select>,
    result_choice: Option<Outcome>,
    position_match: PositionMatch,
    synced_filter: Option<FilterKey>,
    pending_filter_echo: Option<FilterKey>,
    synced_player_search: Option<Option<String>>,
    pending_player_echo: Option<Option<String>>,
    synced_tournament_search: Option<Option<String>>,
    pending_tournament_echo: Option<Option<String>>,
    list_state: ListState,
    players_list: ListState,
    tournaments_list: ListState,
    shown_games: ShownRows,
    shown_players: ShownRows,
    shown_tournaments: ShownRows,
    list_focus: FocusHandle,
    players_focus: FocusHandle,
    tournaments_focus: FocusHandle,
    selected_player: Option<String>,
    selected_tournament: Option<String>,
    filters_expanded: bool,
}
