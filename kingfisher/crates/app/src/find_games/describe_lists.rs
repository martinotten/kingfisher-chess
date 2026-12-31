//! Requests and rows for player and tournament lists and single game loads.

use std::path::PathBuf;

use super::describe_game::{GameId, MAX_PAGE_SIZE, SortDirection};

fn default_limit() -> usize {
    100
}

fn default_player_sort() -> PlayerSort {
    PlayerSort::Rating
}

fn default_tournament_sort() -> TournamentSort {
    TournamentSort::Games
}

/// Sort field of a player list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayerSort {
    /// Player name.
    Name,
    /// Highest rating.
    #[default]
    Rating,
    /// Number of games.
    Games,
}

/// Sort field of a tournament list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TournamentSort {
    /// Event name.
    Name,
    /// Number of games.
    #[default]
    Games,
}

/// Player list request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListPlayersRequest {
    /// Database to list from.
    pub database: PathBuf,
    /// Optional name terms, case and accent insensitive.
    pub text: Option<String>,
    /// Sort field.
    pub sort: PlayerSort,
    /// Sort direction.
    pub direction: SortDirection,
    /// Return players strictly after this cursor.
    pub after: Option<PlayerCursor>,
    /// Page size between 1 and [`MAX_PAGE_SIZE`].
    pub limit: usize,
}

impl ListPlayersRequest {
    /// Creates a request with the default order and page size.
    pub fn new(database: PathBuf) -> Self {
        Self {
            database,
            text: None,
            sort: default_player_sort(),
            direction: SortDirection::Descending,
            after: None,
            limit: default_limit(),
        }
    }
}

impl Default for ListPlayersRequest {
    fn default() -> Self {
        Self::new(PathBuf::new())
    }
}

/// Cursor after the last player of the previous page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerCursor {
    /// Sort key of the previous player; zero for name order.
    pub sort_key: i64,
    /// Player name tie-breaker.
    pub name: String,
}

/// One listed player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerRow {
    /// Player name.
    pub name: String,
    /// Highest rating seen in any game, if known.
    pub highest_rating: Option<i32>,
    /// Number of games the player appears in.
    pub games: u64,
}

/// One player page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerPage {
    /// Players in order.
    pub rows: Vec<PlayerRow>,
    /// Total players matching the text filter.
    pub total: u64,
    /// Cursor for the next page when this page is full.
    pub next: Option<PlayerCursor>,
}

/// Tournament list request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListTournamentsRequest {
    /// Database to list from.
    pub database: PathBuf,
    /// Optional name terms, case and accent insensitive.
    pub text: Option<String>,
    /// Sort field.
    pub sort: TournamentSort,
    /// Sort direction.
    pub direction: SortDirection,
    /// Return tournaments strictly after this cursor.
    pub after: Option<TournamentCursor>,
    /// Page size between 1 and [`MAX_PAGE_SIZE`].
    pub limit: usize,
}

impl ListTournamentsRequest {
    /// Creates a request with the default order and page size.
    pub fn new(database: PathBuf) -> Self {
        Self {
            database,
            text: None,
            sort: default_tournament_sort(),
            direction: SortDirection::Descending,
            after: None,
            limit: default_limit(),
        }
    }
}

impl Default for ListTournamentsRequest {
    fn default() -> Self {
        Self::new(PathBuf::new())
    }
}

/// Cursor after the last tournament of the previous page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TournamentCursor {
    /// Sort key of the previous tournament; zero for name order.
    pub sort_key: i64,
    /// Tournament name tie-breaker.
    pub name: String,
}

/// One listed tournament.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TournamentRow {
    /// Event name.
    pub name: String,
    /// Number of games in the event.
    pub games: u64,
}

/// One tournament page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TournamentPage {
    /// Tournaments in order.
    pub rows: Vec<TournamentRow>,
    /// Total tournaments matching the text filter.
    pub total: u64,
    /// Cursor for the next page when this page is full.
    pub next: Option<TournamentCursor>,
}

/// Request to open one game as a game tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadGameRequest {
    /// Database containing the game.
    pub database: PathBuf,
    /// Game identifier.
    pub id: GameId,
}

const _: () = assert!(MAX_PAGE_SIZE > 0);
