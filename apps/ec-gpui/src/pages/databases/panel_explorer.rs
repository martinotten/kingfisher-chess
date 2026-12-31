//! Lichess explorer requests of the Database panel.

use super::DEFAULT_FEN;
use super::explorer_mock::explorer_mock_dir;
use super::panel_state::{DatabasePanelState, DbPanelSource, DbPanelTab};
use super::panel_stats::{OpeningRow, opening_rows_from_explorer};
use crate::Workspace;
use crate::i18n::text as t;
use ec_accounts::{
    AccessToken, AccountsError, AccountsService, CancelToken, ExplorerClient, ExplorerEndpoint,
    ExplorerError, HttpClient, LichessExplorerOptions, MastersExplorerOptions, NetworkPolicy,
    PositionData, PositionGame,
};
use ec_db::{NormalizedGame, Outcome};
use ec_domain::Tree;
use gpui::Context;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CLIENT_VERSION: Option<&str> = Some(env!("CARGO_PKG_VERSION"));

type ExplorerResult = Result<(Vec<OpeningRow>, Vec<NormalizedGame>), PanelExplorerError>;

/// What an explorer result was requested for.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ExplorerKey {
    pub(super) source: DbPanelSource,
    pub(super) fen: String,
    pub(super) lichess: Option<LichessExplorerOptions>,
    pub(super) masters: Option<MastersExplorerOptions>,
}

#[derive(Clone, Debug)]
pub(super) enum PanelExplorerError {
    Explorer(ExplorerError),
    Cancelled,
}

impl PanelExplorerError {
    fn text(&self) -> String {
        match self {
            Self::Explorer(error) => panel_explorer_error_text(error),
            Self::Cancelled => t("Operation cancelled").to_string(),
        }
    }
}

/// Everything a request needs away from the UI thread.
struct ExplorerRequest {
    key: ExplorerKey,
    token: AccessToken,
    explorer: ExplorerClient,
    network_enabled: bool,
    accounts: AccountsService,
    cancel: CancelToken,
}

impl ExplorerRequest {
    async fn run(self) -> ExplorerResult {
        if !self.network_enabled {
            let endpoint = explorer_endpoint(self.key.source, self.key.lichess.as_ref());
            let error = ExplorerError::NetworkDisabled { endpoint };
            return Err(PanelExplorerError::Explorer(error));
        }
        if self.cancel.is_cancelled() {
            return Err(PanelExplorerError::Cancelled);
        }
        let data = self.position().await.map_err(|error| match error {
            ExplorerError::Cancelled => PanelExplorerError::Cancelled,
            error => PanelExplorerError::Explorer(error),
        })?;
        let openings = opening_rows_from_explorer(&data.moves);
        let games = data.top_games.or(data.recent_games).unwrap_or_default();
        Ok((openings, self.games(&games).await?))
    }

    async fn position(&self) -> Result<PositionData, ExplorerError> {
        let (fen, token, cancel) = (&self.key.fen, Some(&self.token), &self.cancel);
        match self.key.source {
            DbPanelSource::LichessAll => {
                let options = self.key.lichess.clone().unwrap_or_default();
                let explorer = &self.explorer;
                explorer
                    .get_lichess_games(fen, &options, token, cancel)
                    .await
            }
            DbPanelSource::LichessMasters => {
                let options = self.key.masters.clone().unwrap_or_default();
                let explorer = &self.explorer;
                explorer
                    .get_master_games(fen, &options, token, cancel)
                    .await
            }
            DbPanelSource::Local => Ok(PositionData::default()),
        }
    }

    /// Downloads the moves of `games`, leaving out those that can't be read.
    async fn games(
        &self,
        games: &[PositionGame],
    ) -> Result<Vec<NormalizedGame>, PanelExplorerError> {
        let mut normalized = Vec::new();
        for (index, game) in games.iter().enumerate() {
            if self.cancel.is_cancelled() {
                return Err(PanelExplorerError::Cancelled);
            }
            match self.accounts.get_lichess_game(&game.id, &self.cancel).await {
                Ok(pgn) => normalized.extend(normalized_from_pgn(&pgn, game, index as i32)),
                Err(AccountsError::Cancelled) => return Err(PanelExplorerError::Cancelled),
                Err(_) => {}
            }
        }
        Ok(normalized)
    }
}

impl DatabasePanelState {
    /// Returns the generation that [`Self::finish_explorer`] expects.
    fn begin_explorer(&mut self, key: ExplorerKey, cancel: CancelToken) -> u64 {
        self.reset_explorer();
        self.explorer_loading = true;
        self.explorer_attempt_key = Some(key);
        self.explorer_cancel = Some(cancel);
        self.explorer_generation
    }

    /// Returns whether the result was still wanted.
    pub(super) fn finish_explorer(
        &mut self,
        generation: u64,
        key: ExplorerKey,
        result: ExplorerResult,
    ) -> bool {
        if self.explorer_generation != generation {
            return false;
        }
        self.explorer_loading = false;
        self.explorer_cancel = None;
        match result {
            Ok((openings, games)) => {
                self.explorer_openings = openings;
                self.explorer_games = games;
                self.explorer_games_page = 1;
                self.explorer_error = None;
                self.selected_game = None;
                self.selected_game_id = None;
            }
            Err(PanelExplorerError::Cancelled) => {
                self.explorer_attempt_key = None;
                self.explorer_done_key = None;
                return true;
            }
            Err(error) => self.explorer_error = Some(error.text()),
        }
        self.explorer_done_key = Some(key);
        true
    }
}

impl Workspace {
    pub(crate) fn set_database_network_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.databases.explorer_network_enabled == enabled {
            return;
        }
        self.databases.explorer_network_enabled = enabled;
        self.databases.explorer = build_explorer_client(
            self.databases.explorer_http.clone(),
            self.databases.explorer_policy.clone(),
            enabled,
        );
        let key = self.current_explorer_key();
        let lichess = &self.databases.panel_options.lichess;
        let panel = &mut self.databases.panel;
        panel.reset_explorer();
        if !enabled && panel.source.is_explorer() {
            let endpoint = explorer_endpoint(panel.source, Some(lichess));
            let error = ExplorerError::NetworkDisabled { endpoint };
            panel.explorer_error = Some(panel_explorer_error_text(&error));
            panel.explorer_attempt_key = key.clone();
            panel.explorer_done_key = key;
        }
        self.sync_database_panel(cx);
        cx.notify();
    }

    pub(super) fn panel_explorer_token(&self) -> Option<AccessToken> {
        if explorer_mock_dir().is_some() {
            return Some(AccessToken::new("mock-token"));
        }
        for session in &self.accounts.sessions {
            let Some(lichess) = &session.lichess else {
                continue;
            };
            if let Ok(Some(token)) = self.accounts.service.lichess_token(&lichess.username)
                && !token.is_empty()
            {
                return Some(token);
            }
        }
        None
    }

    pub(super) fn current_explorer_key(&self) -> Option<ExplorerKey> {
        let panel = &self.databases.panel;
        let fen = panel.fen.clone();
        if fen.trim().is_empty() {
            return None;
        }
        match panel.source {
            DbPanelSource::Local => None,
            DbPanelSource::LichessAll => Some(ExplorerKey {
                source: panel.source,
                fen,
                lichess: Some(self.databases.panel_options.lichess.clone()),
                masters: None,
            }),
            DbPanelSource::LichessMasters => Some(ExplorerKey {
                source: panel.source,
                fen,
                lichess: None,
                masters: Some(self.databases.panel_options.masters.clone()),
            }),
        }
    }

    /// Asks the explorer unless it was already asked for the same.
    pub(super) fn request_explorer_panel(&mut self, cx: &mut Context<Self>) {
        if self.databases.panel.tab == DbPanelTab::Options {
            return;
        }
        let Some(token) = self.panel_explorer_token() else {
            return;
        };
        let Some(key) = self.current_explorer_key() else {
            return;
        };
        if self.databases.panel.explorer_attempt_key.as_ref() == Some(&key) {
            return;
        }
        let cancel = CancelToken::new();
        let panel = &mut self.databases.panel;
        let generation = panel.begin_explorer(key.clone(), cancel.clone());
        let request = ExplorerRequest {
            key: key.clone(),
            token,
            explorer: self.databases.explorer.clone(),
            network_enabled: self.databases.explorer_network_enabled,
            accounts: self.accounts.service.clone(),
            cancel,
        };
        spawn_panel_runtime_call(
            cx,
            &self.accounts.runtime,
            request.run(),
            move |view, result, _cx| {
                view.databases
                    .panel
                    .finish_explorer(generation, key, result);
            },
        );
        cx.notify();
    }
}

fn explorer_endpoint(
    source: DbPanelSource,
    lichess: Option<&LichessExplorerOptions>,
) -> ExplorerEndpoint {
    let player = lichess.and_then(|options| options.player.as_deref());
    match source {
        DbPanelSource::LichessMasters => ExplorerEndpoint::Masters,
        _ if player.is_some_and(|player| !player.is_empty()) => ExplorerEndpoint::Player,
        _ => ExplorerEndpoint::Lichess,
    }
}

pub(super) fn build_explorer_client(
    http: Arc<dyn HttpClient>,
    policy: NetworkPolicy,
    network_enabled: bool,
) -> ExplorerClient {
    ExplorerClient::new(http, policy)
        .with_user_agent_version(CLIENT_VERSION)
        .with_network_enabled(network_enabled)
}

pub(super) fn panel_explorer_error_text(error: &ExplorerError) -> String {
    match error {
        ExplorerError::RateLimited { .. } => {
            let mut text = error.to_string();
            if let Some(hint) = error.retry_hint()
                && !text.contains(&hint)
            {
                text.push_str(&format!(" ({hint})"));
            }
            text
        }
        ExplorerError::NetworkDisabled { .. } => {
            format!("{} {}", error, t("Network access is disabled in Settings."))
        }
        _ => error.to_string(),
    }
}

/// Runs an async explorer/HTTP future on a Tokio runtime off the UI thread
/// and delivers the result on the GPUI foreground executor.
fn spawn_panel_runtime_call<T, Fut>(
    cx: &mut Context<Workspace>,
    runtime: &tokio::runtime::Runtime,
    future: Fut,
    handler: impl FnOnce(&mut Workspace, T, &mut Context<Workspace>) + 'static,
) where
    T: Send + 'static,
    Fut: Future<Output = T> + Send + 'static,
{
    let slot = Arc::new(Mutex::new(None::<T>));
    let task_slot = Arc::clone(&slot);
    runtime.spawn(async move {
        let value = future.await;
        if let Ok(mut slot) = task_slot.lock() {
            *slot = Some(value);
        }
    });
    let executor = cx.background_executor().clone();
    cx.spawn(async move |this, cx| {
        let value = loop {
            let value = slot.lock().ok().and_then(|mut slot| slot.take());
            if let Some(value) = value {
                break value;
            }
            executor.timer(Duration::from_millis(10)).await;
            if this.update(cx, |_, _| ()).is_err() {
                return;
            }
        };
        this.update(cx, |view, cx| {
            handler(view, value, cx);
            cx.notify();
        })
        .ok();
    })
    .detach();
}

fn tag_value(tree: &Tree, name: &str) -> Option<String> {
    tree.tags()
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn mainline_ply_count(tree: &Tree) -> i32 {
    let nodes = tree.nodes();
    let mut current = 0usize;
    let mut count = 0i32;
    while let Some(&child) = nodes.get(current).and_then(|node| node.children.first()) {
        count += 1;
        current = child;
    }
    count
}

/// React's `convertToNormalized`: parse the exported PGN and expose the same
/// `NormalizedGame` shape used by the local database Games table.
fn normalized_from_pgn(pgn: &str, position: &PositionGame, id: i32) -> Option<NormalizedGame> {
    let tree = Tree::parse(pgn).ok()?;
    let white = tag_value(&tree, "White").unwrap_or_else(|| position.white.name.clone());
    let black = tag_value(&tree, "Black").unwrap_or_else(|| position.black.name.clone());
    let white_elo = tag_value(&tree, "WhiteElo").and_then(|value| value.parse::<i32>().ok());
    let black_elo = tag_value(&tree, "BlackElo").and_then(|value| value.parse::<i32>().ok());
    let result = tag_value(&tree, "Result")
        .or_else(|| Some(tree.result().to_string()))
        .and_then(|value| value.parse::<Outcome>().ok())
        .unwrap_or(Outcome::Unknown);
    Some(NormalizedGame {
        id,
        fen: tag_value(&tree, "FEN").unwrap_or_else(|| DEFAULT_FEN.to_string()),
        event: tag_value(&tree, "Event").unwrap_or_default(),
        site: tag_value(&tree, "Site").unwrap_or_default(),
        date: tag_value(&tree, "Date"),
        time: tag_value(&tree, "Time"),
        round: tag_value(&tree, "Round"),
        white,
        white_elo,
        black,
        black_elo,
        result,
        ply_count: Some(mainline_ply_count(&tree)),
        moves: pgn.to_string(),
        time_control: tag_value(&tree, "TimeControl"),
        other: None,
    })
}
