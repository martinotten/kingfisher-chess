//! State of the analysis-board Database panel: what it shows, the results of
//! its requests and the filters that are kept between sessions.

use super::panel_explorer::ExplorerKey;
use super::panel_stats::OpeningRow;
use ec_accounts::{
    CancelToken as AccountsCancelToken, LichessExplorerOptions, MastersExplorerOptions,
};
use ec_db::{CancelToken, NormalizedGame, PositionStats, Sides};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub(crate) const PANEL_OPTIONS_FILE: &str = "database-panel.json";
pub(crate) const PANEL_OPTIONS_VERSION: u32 = 1;
pub(super) const PANEL_DEBOUNCE_MS: u64 = 50;
pub(super) const PANEL_PAGE_SIZE: i32 = 20;

/// Database source selected in the analysis-board Database panel (React
/// `currentDbTypeAtom`, tab-scoped, default Local).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DbPanelSource {
    #[default]
    Local,
    LichessAll,
    LichessMasters,
}

impl DbPanelSource {
    pub(super) fn is_explorer(self) -> bool {
        !matches!(self, Self::Local)
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::LichessAll => "Lichess All",
            Self::LichessMasters => "Lichess Masters",
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::LichessAll => "lichess",
            Self::LichessMasters => "masters",
        }
    }
}

/// Database panel sub-tab (React `currentDbTabAtom`, tab-scoped, default
/// Stats).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DbPanelTab {
    #[default]
    Stats,
    Games,
    Options,
}

impl DbPanelTab {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Stats => "Stats",
            Self::Games => "Games",
            Self::Options => "Options",
        }
    }
}

/// React `currentLocalOptionsAtom` shape (tab-scoped filters). Text fields
/// keep the raw input; [`build_local_panel_query`] validates dates/ELO ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LocalPanelOptions {
    pub player1: String,
    pub player2: String,
    pub elo1_min: String,
    pub elo1_max: String,
    pub elo2_min: String,
    pub elo2_max: String,
    pub tournament: String,
    pub start_date: String,
    pub end_date: String,
    pub sides: Sides,
    pub outcome: Option<String>,
}

impl Default for LocalPanelOptions {
    fn default() -> Self {
        Self {
            player1: String::new(),
            player2: String::new(),
            elo1_min: String::new(),
            elo1_max: String::new(),
            elo2_min: String::new(),
            elo2_max: String::new(),
            tournament: String::new(),
            start_date: String::new(),
            end_date: String::new(),
            sides: Sides::WhiteBlack,
            outcome: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct StoredPanelOptions {
    #[serde(default)]
    pub(crate) version: u32,
    #[serde(default = "LichessExplorerOptions::react_defaults")]
    pub(crate) lichess: LichessExplorerOptions,
    #[serde(default)]
    pub(crate) masters: MastersExplorerOptions,
}

impl Default for StoredPanelOptions {
    fn default() -> Self {
        Self {
            version: PANEL_OPTIONS_VERSION,
            lichess: LichessExplorerOptions::react_defaults(),
            masters: MastersExplorerOptions::react_defaults(),
        }
    }
}

pub(super) struct DatabasePanelState {
    pub(super) fen: String,
    pub(super) reference: Option<PathBuf>,
    pub(super) source: DbPanelSource,
    pub(super) tab: DbPanelTab,
    pub(super) local: LocalPanelOptions,
    pub(super) generation: u64,
    pub(super) games_generation: u64,
    pub(super) debounce_generation: u64,
    pub(super) cancel: Option<CancelToken>,
    pub(super) stats: Vec<PositionStats>,
    pub(super) stats_games_len: usize,
    pub(super) loading_stats: bool,
    pub(super) stats_error: Option<String>,
    pub(super) stats_done: Option<(PathBuf, String)>,
    pub(super) games: Vec<NormalizedGame>,
    pub(super) games_count: Option<i32>,
    pub(super) games_page: i32,
    pub(super) loading_games: bool,
    pub(super) games_error: Option<String>,
    pub(super) games_done: Option<(PathBuf, String, i32)>,
    pub(super) selected_game: Option<usize>,
    pub(super) selected_game_id: Option<i32>,
    pub(super) explorer_generation: u64,
    pub(super) explorer_cancel: Option<AccountsCancelToken>,
    pub(super) explorer_attempt_key: Option<ExplorerKey>,
    pub(super) explorer_done_key: Option<ExplorerKey>,
    pub(super) explorer_openings: Vec<OpeningRow>,
    pub(super) explorer_games: Vec<NormalizedGame>,
    pub(super) explorer_games_page: i32,
    pub(super) explorer_loading: bool,
    pub(super) explorer_error: Option<String>,
}

impl Default for DatabasePanelState {
    fn default() -> Self {
        Self {
            fen: String::new(),
            reference: None,
            source: DbPanelSource::Local,
            tab: DbPanelTab::Stats,
            local: LocalPanelOptions::default(),
            generation: 0,
            games_generation: 0,
            debounce_generation: 0,
            cancel: None,
            stats: Vec::new(),
            stats_games_len: 0,
            loading_stats: false,
            stats_error: None,
            stats_done: None,
            games: Vec::new(),
            games_count: None,
            games_page: 1,
            loading_games: false,
            games_error: None,
            games_done: None,
            selected_game: None,
            selected_game_id: None,
            explorer_generation: 0,
            explorer_cancel: None,
            explorer_attempt_key: None,
            explorer_done_key: None,
            explorer_openings: Vec::new(),
            explorer_games: Vec::new(),
            explorer_games_page: 1,
            explorer_loading: false,
            explorer_error: None,
        }
    }
}

impl DatabasePanelState {
    /// Whether a request is running or may still deliver a result.
    pub(super) fn is_busy(&self) -> bool {
        self.cancel.is_some()
            || self.explorer_cancel.is_some()
            || self.loading_stats
            || self.loading_games
            || self.explorer_loading
    }

    /// Cancels all requests. Results on their way are dropped, and the next
    /// sync starts the requests again.
    pub(super) fn cancel_requests(&mut self) {
        self.cancel_local();
        self.cancel_explorer();
        if self.explorer_loading {
            self.explorer_attempt_key = None;
            self.explorer_done_key = None;
        }
        self.explorer_loading = false;
    }

    /// Forgets the results of the reference database.
    pub(super) fn reset_local(&mut self) {
        self.cancel_local();
        self.stats.clear();
        self.stats_games_len = 0;
        self.games.clear();
        self.games_count = None;
        self.games_page = 1;
        self.stats_error = None;
        self.games_error = None;
        self.selected_game = None;
        self.selected_game_id = None;
    }

    /// Forgets the results of the Lichess explorer.
    pub(super) fn reset_explorer(&mut self) {
        self.cancel_explorer();
        self.explorer_attempt_key = None;
        self.explorer_done_key = None;
        self.explorer_openings.clear();
        self.explorer_games.clear();
        self.explorer_games_page = 1;
        self.explorer_loading = false;
        self.explorer_error = None;
        self.selected_game = None;
        self.selected_game_id = None;
    }

    fn cancel_local(&mut self) {
        if let Some(token) = self.cancel.take() {
            token.cancel();
        }
        self.generation += 1;
        self.games_generation += 1;
        self.loading_stats = false;
        self.loading_games = false;
        self.stats_done = None;
        self.games_done = None;
    }

    fn cancel_explorer(&mut self) {
        if let Some(token) = self.explorer_cancel.take() {
            token.cancel();
        }
        self.explorer_generation += 1;
    }
}
