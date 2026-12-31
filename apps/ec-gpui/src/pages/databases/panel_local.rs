//! Position queries of the Database panel in the reference database.

use super::panel_state::{DatabasePanelState, DbPanelTab, LocalPanelOptions, PANEL_PAGE_SIZE};
use super::{MAX_ELO, db_error_text, normalize_date, spawn_db_future};
use crate::Workspace;
use crate::i18n::text as t;
use ec_db::{
    CancelToken, DbError, GameQuery, GameSort, NormalizedGame, PositionQueryJs, PositionStats,
    QueryOptions, QueryResponse, SortDirection,
};
use gpui::Context;
use std::path::PathBuf;
use std::sync::Arc;

type StatsResult = Result<(Vec<PositionStats>, Vec<NormalizedGame>), DbError>;
type GamesResult = Result<QueryResponse<Vec<NormalizedGame>>, DbError>;

impl DatabasePanelState {
    /// The database and position to query.
    fn local_target(&self) -> Option<(PathBuf, String)> {
        let path = self.reference.clone()?;
        (!self.fen.trim().is_empty()).then(|| (path, self.fen.clone()))
    }

    fn fail_local(&mut self, message: String, (path, fen): (PathBuf, String)) {
        self.stats_error = Some(message.clone());
        self.games_error = Some(message);
        self.loading_stats = false;
        self.loading_games = false;
        self.stats_done = Some((path.clone(), fen.clone()));
        self.games_done = Some((path, fen, self.games_page));
    }

    /// Replaces the token of the running request, which is cancelled.
    fn renew_cancel_token(&mut self) -> CancelToken {
        let token = CancelToken::new();
        if let Some(previous) = self.cancel.replace(token.clone()) {
            previous.cancel();
        }
        token
    }

    /// Returns the generation that [`Self::finish_stats`] expects.
    fn begin_stats(&mut self) -> u64 {
        self.generation += 1;
        self.loading_stats = true;
        self.stats_error = None;
        self.stats.clear();
        self.stats_games_len = 0;
        self.generation
    }

    fn finish_stats(&mut self, generation: u64, target: (PathBuf, String), result: StatsResult) {
        if self.generation != generation {
            return;
        }
        self.loading_stats = false;
        self.cancel = None;
        match result {
            Ok((mut stats, games)) => {
                stats.sort_by_key(|stat| std::cmp::Reverse(stat.total));
                self.stats = stats;
                self.stats_games_len = games.len();
                self.stats_error = None;
            }
            Err(DbError::Cancelled) => {}
            Err(error) => self.stats_error = Some(db_error_text(&error)),
        }
        self.stats_done = Some(target);
    }

    /// Returns the generation that [`Self::finish_games`] expects.
    fn begin_games(&mut self) -> u64 {
        self.games_generation += 1;
        self.loading_games = true;
        self.games_error = None;
        self.games_done = None;
        self.games_generation
    }

    fn finish_games(
        &mut self,
        generation: u64,
        target: (PathBuf, String, i32),
        result: GamesResult,
    ) {
        if self.games_generation != generation {
            return;
        }
        self.loading_games = false;
        self.cancel = None;
        match result {
            Ok(response) => {
                self.games = response.data;
                self.games_count = response.count;
                self.games_error = None;
                self.selected_game = None;
                self.selected_game_id = None;
            }
            Err(error) => self.games_error = Some(db_error_text(&error)),
        }
        self.games_done = Some(target);
    }
}

impl Workspace {
    /// Queries the visible tab unless its result is there or on its way.
    pub(super) fn request_local_panel(&mut self, cx: &mut Context<Self>) {
        let panel = &mut self.databases.panel;
        let Some((path, fen)) = panel.local_target() else {
            return;
        };
        let service = &self.databases.service;
        if service.extension.is_none() {
            let reason = service.extension_error.as_deref().unwrap_or_default();
            let message = t(
                "Position search needs the AIX extension, which is not available on this platform.",
            );
            panel.fail_local(format!("{message} {reason}"), (path, fen));
            return;
        }
        match panel.tab {
            DbPanelTab::Stats => {
                let target = (path, fen);
                if !panel.loading_stats && panel.stats_done.as_ref() != Some(&target) {
                    self.start_panel_stats(target, cx);
                }
            }
            DbPanelTab::Games => {
                let target = (path, fen, panel.games_page);
                if !panel.loading_games && panel.games_done.as_ref() != Some(&target) {
                    self.start_panel_games(target, cx);
                }
            }
            DbPanelTab::Options => {}
        }
    }

    fn start_panel_stats(&mut self, target: (PathBuf, String), cx: &mut Context<Self>) {
        let panel = &mut self.databases.panel;
        let query = match build_local_panel_query(&panel.local, &target.1, None) {
            Ok(query) => query,
            Err(error) => {
                panel.loading_stats = false;
                panel.stats_error = Some(error);
                panel.stats_done = Some(target);
                return;
            }
        };
        let token = panel.renew_cancel_token();
        let generation = panel.begin_stats();
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let path = target.0.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.search_position(path, query, token).await },
            move |view, result, _cx| {
                let panel = &mut view.databases.panel;
                panel.finish_stats(generation, target, result);
            },
        );
        cx.notify();
    }

    fn start_panel_games(&mut self, target: (PathBuf, String, i32), cx: &mut Context<Self>) {
        let panel = &mut self.databases.panel;
        let query = match build_local_panel_query(&panel.local, &target.1, Some(target.2)) {
            Ok(query) => query,
            Err(error) => {
                panel.games_generation += 1;
                panel.loading_games = false;
                panel.games_error = Some(error);
                panel.games_done = Some(target);
                return;
            }
        };
        // `get_games` can't be cancelled; the token marks the panel as busy.
        panel.renew_cancel_token();
        let generation = panel.begin_games();
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let path = target.0.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.get_games(path, query).await },
            move |view, result, _cx| {
                let panel = &mut view.databases.panel;
                panel.finish_games(generation, target, result);
            },
        );
        cx.notify();
    }
}

fn parse_elo_bound(value: &str, default: i32, label: &str) -> Result<i32, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(default);
    }
    value
        .parse::<i32>()
        .map_err(|_| format!("{}: {label}", t("Invalid ELO range")))
}

/// `None` when both bounds are left at their defaults.
fn elo_range(min: &str, max: &str) -> Result<Option<(i32, i32)>, String> {
    let min = parse_elo_bound(min, 0, t("Min ELO"))?;
    let max = parse_elo_bound(max, MAX_ELO, t("Max ELO"))?;
    if min < 0 || max < 0 || min > max {
        return Err(t("Invalid ELO range").to_string());
    }
    Ok((min != 0 || max != MAX_ELO).then_some((min, max)))
}

/// Builds the local `search_position` / `query_games` GameQuery from the
/// panel filters and the board position (React `fetchOpening` local branch).
pub(super) fn build_local_panel_query(
    options: &LocalPanelOptions,
    fen: &str,
    page: Option<i32>,
) -> Result<GameQuery, String> {
    let player1 = options.player1.trim().to_string();
    let player2 = options.player2.trim().to_string();
    let tournament = options.tournament.trim().to_string();
    let range1 = elo_range(&options.elo1_min, &options.elo1_max)?;
    let range2 = elo_range(&options.elo2_min, &options.elo2_max)?;
    let start_date = normalize_date(&options.start_date)?;
    let end_date = normalize_date(&options.end_date)?;
    if let (Some(start), Some(end)) = (&start_date, &end_date)
        && start > end
    {
        return Err(t("The start date must be before the end date.").to_string());
    }
    let fen = fen.trim();
    let query_options = page.map(|page| QueryOptions {
        skip_count: false,
        page: Some(page.max(1)),
        page_size: Some(PANEL_PAGE_SIZE),
        sort: GameSort::AverageElo,
        direction: SortDirection::Desc,
    });
    Ok(GameQuery {
        options: query_options,
        player1: (!player1.is_empty()).then_some(player1),
        player2: (!player2.is_empty()).then_some(player2),
        tournament: (!tournament.is_empty()).then_some(tournament),
        start_date,
        end_date,
        range1,
        range2,
        sides: Some(options.sides.clone()),
        outcome: options.outcome.clone(),
        position: (!fen.is_empty()).then(|| PositionQueryJs {
            fen: fen.to_string(),
            type_: "exact".into(),
        }),
        wanted_result: None,
    })
}
