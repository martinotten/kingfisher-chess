//! Requests and rows of the game page search.

use std::path::PathBuf;

use kingfisher_domain::game_tree::Outcome;

use crate::filter_games::{BoardCondition, GameFilter};

/// Largest page accepted by the game and list searches.
pub const MAX_PAGE_SIZE: usize = 1_000;

/// Stable database game identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GameId(pub u64);

/// Primary sort field of a game page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameSort {
    /// Game identifier.
    #[default]
    Id,
    /// Date key with partial dates sorted by their earliest day.
    Date,
    /// White rating with missing ratings as zero.
    WhiteElo,
    /// Black rating with missing ratings as zero.
    BlackElo,
    /// Sum of both ratings with missing ratings as zero.
    AverageElo,
    /// Number of plies.
    PlyCount,
}

/// Sort direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortDirection {
    /// Smaller keys first.
    Ascending,
    /// Larger keys first.
    #[default]
    Descending,
}

/// Sort field and direction of a game page or list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameOrder {
    /// Primary field.
    pub sort: GameSort,
    /// Direction of the primary field.
    pub direction: SortDirection,
}

/// Position after the last row of the previous page.
///
/// The cursor is a stable "after this game" point in the chosen order. If an
/// import finishes between pages, newly added games may appear on a later page
/// when they sort after the cursor, but existing games of the previous page's
/// order are neither duplicated nor skipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameCursor {
    /// Sort key of the previous last row.
    pub sort_key: i64,
    /// Identifier tie-breaker of the previous last row.
    pub id: GameId,
}

/// One game page request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindGamesRequest {
    /// Database to search.
    pub database: PathBuf,
    /// Cheap game constraints.
    pub filter: GameFilter,
    /// Optional board condition requiring replay.
    pub condition: Option<BoardCondition>,
    /// Chosen order; ties are broken by descending id.
    pub order: GameOrder,
    /// Return games strictly after this cursor in the chosen order.
    /// When `None`, the result also counts all matching games.
    pub after: Option<GameCursor>,
    /// Maximum number of games to return, between 1 and [`MAX_PAGE_SIZE`].
    pub limit: usize,
}

impl Default for FindGamesRequest {
    fn default() -> Self {
        Self {
            database: PathBuf::new(),
            filter: GameFilter::default(),
            condition: None,
            order: GameOrder::default(),
            after: None,
            limit: MAX_PAGE_SIZE,
        }
    }
}

/// One row of a game page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameRow {
    /// Game identifier.
    pub id: GameId,
    /// White player.
    pub white: Option<String>,
    /// White rating.
    pub white_rating: Option<i32>,
    /// White title.
    pub white_title: Option<String>,
    /// Black player.
    pub black: Option<String>,
    /// Black rating.
    pub black_rating: Option<i32>,
    /// Black title.
    pub black_title: Option<String>,
    /// Event name.
    pub event: Option<String>,
    /// Site name.
    pub site: Option<String>,
    /// Round text.
    pub round: Option<String>,
    /// Date as written.
    pub date: Option<String>,
    /// Result.
    pub result: Outcome,
    /// Time control.
    pub time_control: Option<String>,
    /// Main-line ply count.
    pub ply_count: u32,
    /// First ply where the board condition held, if a condition was asked.
    pub matched_ply: Option<u32>,
}

/// Progress while replaying a board condition.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindGamesProgress {
    /// Games read so far.
    pub scanned: u64,
    /// Games matching the condition so far.
    pub matched: u64,
}

/// Result returned after a search job finishes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindGamesResult {
    /// Total matching games when this was the first page (`after` was `None`);
    /// later pages stop once their rows are full and do not count everything.
    pub total: Option<u64>,
    /// Page rows emitted through [`FindGamesEvent::Hits`].
    pub returned: usize,
    /// Cursor for the next page when a full page was returned.
    pub next: Option<GameCursor>,
}

/// Events reported while a game page search runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindGamesEvent {
    /// A batch of page rows in order.
    Hits(Vec<GameRow>),
    /// Progress counters for a board condition scan.
    Progress(FindGamesProgress),
    /// Total matching games, arriving after the page rows on the first page.
    Count(u64),
}
