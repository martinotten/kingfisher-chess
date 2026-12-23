//! Databases pages, analysis-board database panel and database game editing.
//!
//! New databases live in the GPUI preview profile's `databases/` directory.
//! Existing databases can be opened explicitly for browsing, but stay
//! read-only at the GPUI layer (ec-db opens DuckDB pools read-write).

use self::fen_widget::{FenEdit, FenWidget};
use self::panel_explorer::build_explorer_client;
use self::panel_options::PanelOptionFields;
use self::panel_state::{DatabasePanelState, StoredPanelOptions};
use crate::board::{index, piece_path, position};
use crate::catalog::{self, CatalogPhase, InstallJob};
#[path = "fen_editor.rs"]
pub(crate) mod fen_editor;

mod add_dialog;
mod board_panel;
mod details_panel;
mod explorer_mock;
mod fen_widget;
mod keys;
mod list_card;
mod list_page;
#[cfg(test)]
mod page_tests;
mod panel_explorer;
mod panel_games;
mod panel_local;
mod panel_notices;
mod panel_options;
#[cfg(test)]
mod panel_options_tests;
mod panel_options_view;
mod panel_state;
mod panel_stats;
mod panel_sync;
#[cfg(test)]
mod panel_tests;
mod tournament_preview;
mod view_page;
#[cfg(test)]
mod view_tests;
mod widgets;

pub(crate) use self::explorer_mock::explorer_mock_http;
pub(crate) use self::panel_state::{DbPanelSource, DbPanelTab, LocalPanelOptions};

use crate::document::DatabaseOrigin;
use crate::fonts::SymbolFallback;
use crate::i18n::text as t;
use crate::text_input::TextField;
use crate::theme;
use crate::ui::{
    button, card, icon, icon_button, primary_button, segment, segment_group, tooltip_owned,
};
use crate::{Document, Page, PanelTab, Workspace};
use ec_accounts::{
    CancelToken as CatalogCancelToken, DatabaseCatalogEntry, ExplorerClient, HttpClient,
    NetworkPolicy, ReqwestHttpClient, database_target_path,
};
use ec_db::scoutfish::{
    ConditionRule, ConditionRuleType, PIECES, QueryMode as ScoutfishMode, STM_OPTIONS,
    ScoutfishCondition, ScoutfishQueryState, build_imbalance, build_material, build_scoutfish_json,
    build_scoutfish_json_string, change_query_mode, create_empty_condition, create_empty_rule,
    get_available_rule_types, get_default_query_state, get_duplicate_rule_types,
    has_duplicate_rules, parse_imbalance, parse_material, parse_piece_counts,
    serialize_piece_counts,
};
use ec_db::{
    CancelToken, DatabaseInfo, DbError, DbProgressEvent, DbProgressSink, DbService, Event,
    GameQuery, GameSort, NormalizedGame, Outcome, Player, PlayerGameInfo, PlayerQuery, PlayerSort,
    PositionQueryJs, QueryOptions, Sides, SortDirection, TournamentQuery, TournamentSort,
    channel_sink,
};
use ec_domain::Tree;
use gpui::{
    AnyElement, App, Context, Div, Entity, MouseButton, Role, Stateful, UniformListScrollHandle,
    div, prelude::*, px, relative, uniform_list,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const STATE_FILE: &str = "databases.json";
const DEFAULT_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const GAME_ROW_HEIGHT: f32 = 46.;
const PLAYER_ROW_HEIGHT: f32 = 36.;
const TOURNAMENT_ROW_HEIGHT: f32 = 36.;

#[derive(Default, Clone, Serialize, Deserialize)]
pub(crate) struct DatabaseProfileState {
    #[serde(default)]
    pub(crate) opened: Vec<PathBuf>,
    #[serde(default)]
    pub(crate) reference: Option<PathBuf>,
    /// Per-database persistence for the Games filter panel disclosure.
    #[serde(default)]
    pub(crate) filters_open: BTreeMap<String, bool>,
}

/// Owned runtime + `ec-db` service. All blocking DuckDB work runs on the
/// runtime's blocking pool; long jobs expose progress through a bounded sink.
pub(crate) struct DatabaseService {
    pub(crate) runtime: tokio::runtime::Runtime,
    pub(crate) db: DbService,
    pub(crate) extension: Option<PathBuf>,
    pub(crate) extension_error: Option<String>,
}

impl Databases {
    #[cfg(test)]
    pub(crate) fn panel_stats_error(&self) -> Option<String> {
        self.panel.stats_error.clone()
    }
}

impl Workspace {
    /// Perf-recorder hook: import a PGN into a disposable managed database
    /// without going through the add-database dialog.
    pub(crate) fn perf_start_import(
        &mut self,
        pgn: PathBuf,
        cx: &mut Context<Self>,
    ) -> Result<PathBuf, String> {
        let Some(dir) = self.database_dir() else {
            return Err("database storage directory unavailable".into());
        };
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let dest = dir.join("perf-db.duckdb");
        if dest.exists() {
            std::fs::remove_file(&dest).map_err(|error| error.to_string())?;
        }
        self.start_import_job(vec![pgn], dest.clone(), "Perf DB".into(), None, cx);
        Ok(dest)
    }

    pub(crate) fn perf_database_busy(&self) -> bool {
        self.databases.job.is_some()
    }

    pub(crate) fn perf_database_error(&self) -> String {
        self.databases.error.clone()
    }

    /// `(loading, loaded_rows, total_games, error)` for the open database view.
    pub(crate) fn perf_games_state(&self) -> Option<(bool, usize, usize, String)> {
        self.databases.view.as_ref().map(|view| {
            (
                view.games_loading,
                view.games.len(),
                view.games_count.unwrap_or(view.games.len() as i32).max(0) as usize,
                view.games_error.clone(),
            )
        })
    }
}

impl DatabaseService {
    fn new() -> Self {
        let resolved = resolve_aix_extension();
        let (extension, extension_error) = match resolved {
            Some(path) => match Self::probe(&path) {
                Ok(()) => (Some(path), None),
                Err(error) => (
                    None,
                    Some(format!(
                        "{}{}: {error}",
                        t("The AIX extension could not be loaded on this platform."),
                        path.display()
                    )),
                ),
            },
            None => (
                None,
                Some(
                    t("aixchess.duckdb_extension was not found next to the application resources.")
                        .to_string(),
                ),
            ),
        };
        let db = match &extension {
            Some(path) => DbService::with_extension_path(path.clone()),
            None => DbService::default(),
        };
        Self::from_parts(db, extension, extension_error)
    }

    /// A service without the AIX extension, whatever this machine has installed.
    #[cfg(test)]
    pub(crate) fn without_extension() -> Self {
        Self::from_parts(DbService::default(), None, None)
    }

    fn from_parts(
        db: DbService,
        extension: Option<PathBuf>,
        extension_error: Option<String>,
    ) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("ec-db")
            .enable_all()
            .build()
            .expect("failed to create database runtime");
        Self {
            runtime,
            db,
            extension,
            extension_error,
        }
    }

    /// Probes that DuckDB on this host can actually load `path` by opening a
    /// scratch database built without the extension and then re-opening it
    /// through a service configured with `path`.
    ///
    /// Results are cached per path for the process lifetime: probing loads the
    /// extension into a scratch DuckDB and can be slow (or wait on a loader
    /// error for an incompatible build) without changing for the same file.
    pub(crate) fn probe(path: &Path) -> Result<(), String> {
        use std::collections::HashMap;
        use std::sync::{Mutex, OnceLock};
        static CACHE: OnceLock<Mutex<HashMap<PathBuf, Result<(), String>>>> = OnceLock::new();
        let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(guard) = cache.lock()
            && let Some(result) = guard.get(path)
        {
            return result.clone();
        }
        let result = Self::probe_uncached(path);
        if let Ok(mut guard) = cache.lock() {
            guard.insert(path.to_path_buf(), result.clone());
        }
        result
    }

    fn probe_uncached(path: &Path) -> Result<(), String> {
        if !path.is_file() {
            return Err(format!("not found at {}", path.display()));
        }
        check_extension_platform(path)?;
        let scratch = tempfile::tempdir().map_err(|error| error.to_string())?;
        let pgn = scratch.path().join("probe.pgn");
        std::fs::write(
            &pgn,
            "[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 *\n",
        )
        .map_err(|error| error.to_string())?;
        let file = scratch.path().join("probe.duckdb");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?;
        let seed = DbService::default();
        runtime
            .block_on(seed.convert_pgn(
                vec![pgn],
                file.clone(),
                None,
                "Probe".into(),
                None,
                Arc::new(ec_db::NoopProgressSink),
                CancelToken::new(),
            ))
            .map_err(|error| error.to_string())?;
        let service = DbService::with_extension_path(path);
        runtime
            .block_on(service.get_db_info(file))
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

/// Resolves the packaged AIX extension through the shared installed-app
/// resource resolver (`src/resources.rs`), including legacy `/usr/lib` and
/// `/usr/libexec/kingfisher-chess` copies and `EC_AIX_EXTENSION`.
fn resolve_aix_extension() -> Option<PathBuf> {
    crate::resources::aix_extension_path()
}

/// Rejects a DuckDB extension built for another operating system before
/// handing it to DuckDB (loading a mismatched binary can block for a long
/// loader timeout before failing).
fn check_extension_platform(path: &Path) -> Result<(), String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)
        .map_err(|_| format!("extension at {} is too short", path.display()))?;
    let format = if magic == *b"\x7fELF" {
        "ELF"
    } else if magic == [0xcf, 0xfa, 0xed, 0xfe]
        || magic == [0xce, 0xfa, 0xed, 0xfe]
        || magic == [0xca, 0xfe, 0xba, 0xbe]
        || magic == [0xbe, 0xba, 0xfe, 0xca]
    {
        "Mach-O"
    } else if &magic[..2] == b"MZ" {
        "PE"
    } else {
        "unknown"
    };
    let expected = if cfg!(target_os = "macos") {
        "Mach-O"
    } else if cfg!(target_os = "windows") {
        "PE"
    } else {
        "ELF"
    };
    if format != expected {
        return Err(format!(
            "extension at {} is {format}, but this platform requires {expected}",
            path.display()
        ));
    }
    Ok(())
}

struct CancelOnProgressSink {
    inner: Arc<dyn DbProgressSink>,
    threshold: u32,
    token: CancelToken,
}

impl DbProgressSink for CancelOnProgressSink {
    fn emit(&self, event: DbProgressEvent) {
        if let DbProgressEvent::Convert { games, .. } = &event
            && *games >= self.threshold
        {
            self.token.cancel();
        }
        self.inner.emit(event);
    }
}

fn spawn_db_future<T, Fut>(
    cx: &mut Context<Workspace>,
    service: &Arc<DatabaseService>,
    future: Fut,
    handler: impl FnOnce(&mut Workspace, T, &mut Context<Workspace>) + 'static,
) where
    T: Send + 'static,
    Fut: Future<Output = T> + Send + 'static,
{
    let slot = Arc::new(Mutex::new(None::<T>));
    let task_slot = Arc::clone(&slot);
    service.runtime.spawn(async move {
        let value = future.await;
        if let Ok(mut slot) = task_slot.lock() {
            *slot = Some(value);
        }
    });
    let executor = cx.background_executor().clone();
    cx.spawn(async move |this, cx| {
        loop {
            let value = slot.lock().ok().and_then(|mut slot| slot.take());
            if let Some(value) = value {
                this.update(cx, |view, cx| {
                    handler(view, value, cx);
                    cx.notify();
                })
                .ok();
                return;
            }
            executor.timer(Duration::from_millis(10)).await;
            if this.update(cx, |_, _| ()).is_err() {
                return;
            }
        }
    })
    .detach();
}

fn spawn_db_future_in<T, Fut>(
    cx: &mut Context<Workspace>,
    window: &mut gpui::Window,
    service: &Arc<DatabaseService>,
    future: Fut,
    handler: impl FnOnce(&mut Workspace, &mut gpui::Window, T, &mut Context<Workspace>) + 'static,
) where
    T: Send + 'static,
    Fut: Future<Output = T> + Send + 'static,
{
    let slot = Arc::new(Mutex::new(None::<T>));
    let task_slot = Arc::clone(&slot);
    service.runtime.spawn(async move {
        let value = future.await;
        if let Ok(mut slot) = task_slot.lock() {
            *slot = Some(value);
        }
    });
    let executor = cx.background_executor().clone();
    cx.spawn_in(window, async move |this, cx| {
        loop {
            let value = slot.lock().ok().and_then(|mut slot| slot.take());
            if let Some(value) = value {
                this.update_in(cx, |view, window, cx| {
                    handler(view, window, value, cx);
                    cx.notify();
                })
                .ok();
                return;
            }
            executor.timer(Duration::from_millis(10)).await;
            if this.update(cx, |_, _| ()).is_err() {
                return;
            }
        }
    })
    .detach();
}

/// Runs an `ec-db` future on the owned runtime and forwards its progress
/// events from `ec_db::channel_sink` into GPUI state.
fn spawn_progress_task<T, Fut>(
    cx: &mut Context<Workspace>,
    service: &Arc<DatabaseService>,
    token: CancelToken,
    cancel_after_games: Option<u32>,
    build: impl FnOnce(Arc<dyn DbProgressSink>, CancelToken) -> Fut + Send + 'static,
    mut on_event: impl FnMut(&mut Workspace, DbProgressEvent) + 'static,
    mut on_done: impl FnMut(&mut Workspace, Result<T, DbError>, &mut Context<Workspace>) + 'static,
) where
    T: Send + 'static,
    Fut: Future<Output = Result<T, DbError>> + Send + 'static,
{
    let (mut rx, sink) = channel_sink(256);
    let sink: Arc<dyn DbProgressSink> = match cancel_after_games {
        Some(threshold) => Arc::new(CancelOnProgressSink {
            inner: sink,
            threshold,
            token: token.clone(),
        }),
        None => sink,
    };
    let queue = Arc::new(Mutex::new(Vec::<DbProgressEvent>::new()));
    let drain_queue = Arc::clone(&queue);
    service.runtime.spawn(async move {
        while let Some(event) = rx.recv().await {
            if let Ok(mut queue) = drain_queue.lock() {
                queue.push(event);
            }
        }
    });
    let slot = Arc::new(Mutex::new(None::<Result<T, DbError>>));
    let task_slot = Arc::clone(&slot);
    let future = build(sink, token);
    service.runtime.spawn(async move {
        let result = future.await;
        if let Ok(mut slot) = task_slot.lock() {
            *slot = Some(result);
        }
    });
    let executor = cx.background_executor().clone();
    cx.spawn(async move |this, cx| {
        let mut result: Option<Result<T, DbError>> = None;
        let mut waited = false;
        loop {
            let events: Vec<DbProgressEvent> = queue
                .lock()
                .ok()
                .map(|mut queue| queue.drain(..).collect())
                .unwrap_or_default();
            let got = if result.is_none() {
                slot.lock().ok().and_then(|mut slot| slot.take())
            } else {
                None
            };
            if got.is_some() {
                result = got;
                waited = false;
            } else if result.is_some() {
                waited = true;
            }
            if !events.is_empty()
                && this
                    .update(cx, |view, _| {
                        for event in events {
                            on_event(view, event);
                        }
                    })
                    .is_err()
            {
                return;
            }
            if waited && result.is_some() {
                let result = result.take().unwrap();
                let mut done = false;
                if this
                    .update(cx, |view, cx| {
                        on_done(view, result, cx);
                        cx.notify();
                        done = true;
                    })
                    .is_err()
                {
                    return;
                }
                if done {
                    return;
                }
            }
            executor.timer(Duration::from_millis(10)).await;
            if this.update(cx, |_, _| ()).is_err() {
                return;
            }
        }
    })
    .detach();
}

#[derive(Clone)]
pub(crate) struct DatabaseEntry {
    pub(crate) path: PathBuf,
    pub(crate) info: Option<DatabaseInfo>,
    pub(crate) error: String,
    pub(crate) managed: bool,
}

impl DatabaseEntry {
    fn filename(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.display().to_string())
    }

    fn title(&self) -> String {
        self.info
            .as_ref()
            .map(|info| {
                if info.title.trim().is_empty() {
                    info.filename.clone()
                } else {
                    info.title.clone()
                }
            })
            .unwrap_or_else(|| self.filename())
    }

    fn description(&self) -> String {
        self.info
            .as_ref()
            .map(|info| info.description.clone())
            .unwrap_or_else(|| self.error.clone())
    }

    pub(crate) fn ready(&self) -> Option<&DatabaseInfo> {
        self.info.as_ref().filter(|info| !info.needs_conversion)
    }

    fn is_legacy(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.needs_conversion)
    }

    fn is_error(&self) -> bool {
        self.info.is_none()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AddTab {
    Web,
    Import,
    Open,
}

struct GameFilterFields {
    player1: Entity<TextField>,
    player2: Entity<TextField>,
    elo1_min: Entity<TextField>,
    elo1_max: Entity<TextField>,
    elo2_min: Entity<TextField>,
    elo2_max: Entity<TextField>,
    event: Entity<TextField>,
    from: Entity<TextField>,
    to: Entity<TextField>,
    position: Entity<TextField>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PositionFilter {
    Fen(String),
    Scoutfish(String),
}

pub(crate) struct ScoutfishModalState {
    pub(crate) state: ScoutfishQueryState,
    pub(crate) show_json: bool,
    selected_piece: Option<char>,
    open_boards: HashSet<(String, usize)>,
    rule_type_open: Option<(String, usize)>,
    collapsed: HashSet<String>,
    fields: RefCell<HashMap<String, Entity<TextField>>>,
}

impl ScoutfishModalState {
    fn new() -> Self {
        Self {
            state: get_default_query_state(),
            show_json: false,
            selected_piece: None,
            open_boards: HashSet::new(),
            rule_type_open: None,
            collapsed: HashSet::new(),
            fields: RefCell::new(HashMap::new()),
        }
    }

    fn clear_fields(&self) {
        self.fields.borrow_mut().clear();
    }
}

pub(crate) struct PositionEditorState {
    pub(crate) open: bool,
    selected_piece: Option<char>,
}

struct PlayerFilterFields {
    min_elo: Entity<TextField>,
    max_elo: Entity<TextField>,
}

enum JobKind {
    Import { dest: PathBuf },
    Legacy { dest: PathBuf },
    AddGames { dest: PathBuf },
}

struct DatabaseJob {
    id: u64,
    kind: JobKind,
    label: String,
    cancel: CancelToken,
    cancelling: bool,
    progress_games: u32,
    progress_elapsed: u32,
    progress_name: Option<String>,
    _temp_dir: Option<tempfile::TempDir>,
}

enum JobOutcome {
    Done,
    Cancelled,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DbTab {
    Games,
    Players,
    Tournaments,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TournamentTab {
    Games,
    Leaderboard,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TournamentSortField {
    Date,
    PlyCount,
}

#[derive(Default)]
struct GameSelection {
    ids: HashSet<i32>,
}

pub(crate) struct DatabaseViewState {
    pub(crate) path: PathBuf,
    title: String,
    managed: bool,
    tab: DbTab,
    // Games
    games: Vec<NormalizedGame>,
    games_count: Option<i32>,
    games_loading: bool,
    games_error: String,
    games_generation: u64,
    games_page: i32,
    games_page_size: i32,
    games_sort: GameSort,
    games_direction: SortDirection,
    filter_sides: Sides,
    filter_outcome: Option<String>,
    filters_open: bool,
    games_selection: GameSelection,
    selected_game: Option<usize>,
    selected_game_id: Option<i32>,
    preview_tree: Option<Tree>,
    // Players
    players: Vec<Player>,
    players_count: Option<i32>,
    players_loading: bool,
    players_error: String,
    players_generation: u64,
    players_debounce: u64,
    players_page: i32,
    players_page_size: i32,
    players_sort: PlayerSort,
    players_direction: SortDirection,
    selected_player: Option<usize>,
    selected_player_name: Option<String>,
    player_info: Option<PlayerGameInfo>,
    player_info_loading: bool,
    player_info_error: String,
    player_info_generation: u64,
    player_progress: Option<f64>,
    // Tournaments
    tournaments: Vec<Event>,
    tournaments_count: Option<i32>,
    tournaments_loading: bool,
    tournaments_error: String,
    tournaments_generation: u64,
    tournaments_debounce: u64,
    tournaments_page: i32,
    tournaments_page_size: i32,
    tournaments_sort: TournamentSort,
    tournaments_direction: SortDirection,
    selected_tournament: Option<usize>,
    selected_tournament_name: Option<String>,
    tournament_games: Vec<NormalizedGame>,
    tournament_games_loading: bool,
    tournament_games_error: String,
    tournament_games_generation: u64,
    tournament_tab: TournamentTab,
    tournament_page: i32,
    tournament_page_size: i32,
    tournament_sort: TournamentSortField,
    tournament_direction: SortDirection,
}

impl DatabaseViewState {
    fn new(path: PathBuf, title: String, managed: bool) -> Self {
        Self {
            path,
            title,
            managed,
            tab: DbTab::Games,
            games: Vec::new(),
            games_count: None,
            games_loading: false,
            games_error: String::new(),
            games_generation: 0,
            games_page: 1,
            games_page_size: 25,
            games_sort: GameSort::Date,
            games_direction: SortDirection::Desc,
            filter_sides: Sides::WhiteBlack,
            filter_outcome: None,
            filters_open: false,
            games_selection: GameSelection::default(),
            selected_game: None,
            selected_game_id: None,
            preview_tree: None,
            players: Vec::new(),
            players_count: None,
            players_loading: false,
            players_error: String::new(),
            players_generation: 0,
            players_debounce: 0,
            players_page: 1,
            players_page_size: 25,
            players_sort: PlayerSort::Name,
            players_direction: SortDirection::Asc,
            selected_player: None,
            selected_player_name: None,
            player_info: None,
            player_info_loading: false,
            player_info_error: String::new(),
            player_info_generation: 0,
            player_progress: None,
            tournaments: Vec::new(),
            tournaments_count: None,
            tournaments_loading: false,
            tournaments_error: String::new(),
            tournaments_generation: 0,
            tournaments_debounce: 0,
            tournaments_page: 1,
            tournaments_page_size: 25,
            tournaments_sort: TournamentSort::Name,
            tournaments_direction: SortDirection::Asc,
            selected_tournament: None,
            selected_tournament_name: None,
            tournament_games: Vec::new(),
            tournament_games_loading: false,
            tournament_games_error: String::new(),
            tournament_games_generation: 0,
            tournament_tab: TournamentTab::Games,
            tournament_page: 1,
            tournament_page_size: 10,
            tournament_sort: TournamentSortField::Date,
            tournament_direction: SortDirection::Asc,
        }
    }
}

struct CollectionDialog {
    kind: CollectionDialogKind,
    file: PathBuf,
    ids: Vec<i32>,
    title: String,
    create_new: bool,
    destination: Option<PathBuf>,
    error: String,
}

enum CollectionDialogKind {
    Copy,
    Delete,
}

pub(crate) struct Databases {
    pub(crate) service: Arc<DatabaseService>,
    pub(crate) profile_dir: Option<PathBuf>,
    state: DatabaseProfileState,
    pub(crate) entries: Vec<DatabaseEntry>,
    list_generation: u64,
    list_loading: bool,
    pub(crate) search: Entity<TextField>,
    pub(crate) selected: Option<PathBuf>,
    pub(crate) reference: Option<PathBuf>,
    error: String,
    message: String,
    add_open: bool,
    add_tab: AddTab,
    add_files: Vec<PathBuf>,
    add_error: String,
    catalog_entries: Vec<DatabaseCatalogEntry>,
    catalog_loading: bool,
    catalog_error: String,
    catalog_generation: u64,
    catalog_cancel: Option<CatalogCancelToken>,
    downloads: BTreeMap<usize, InstallJob>,
    download_errors: BTreeMap<usize, String>,
    catalog_job_counter: u64,
    add_title: Entity<TextField>,
    add_description: Entity<TextField>,
    edit_title: Entity<TextField>,
    edit_description: Entity<TextField>,
    merge_player1: Entity<TextField>,
    merge_player2: Entity<TextField>,
    job: Option<DatabaseJob>,
    job_counter: u64,
    #[cfg(test)]
    pub(crate) cancel_after_games: Option<u32>,
    delete_confirm: Option<PathBuf>,
    delete_game_confirm: Option<(PathBuf, i32, String)>,
    game_filter_fields: GameFilterFields,
    filter_sides: Sides,
    filter_outcome: Option<String>,
    pub(crate) filter_position: Option<PositionFilter>,
    position_editor: PositionEditorState,
    pub(crate) scoutfish: Option<ScoutfishModalState>,
    player_filter_fields: PlayerFilterFields,
    pub(crate) players_search: Entity<TextField>,
    pub(crate) tournaments_search: Entity<TextField>,
    pub(crate) view: Option<DatabaseViewState>,
    pub(crate) player_card: crate::player_card::PlayerCardState,
    collection_dialog: Option<CollectionDialog>,
    panel: DatabasePanelState,
    panel_options: StoredPanelOptions,
    panel_fields: PanelOptionFields,
    panel_reference_open: bool,
    explorer_http: Arc<dyn HttpClient>,
    explorer_policy: NetworkPolicy,
    explorer_network_enabled: bool,
    explorer: ExplorerClient,
    game_scroll: UniformListScrollHandle,
    player_scroll: UniformListScrollHandle,
    tournament_scroll: UniformListScrollHandle,
}

fn text_field(
    cx: &mut Context<Workspace>,
    debug: &'static str,
    aria: &'static str,
    placeholder: &'static str,
    value: &str,
) -> Entity<TextField> {
    cx.new(|cx| {
        let mut field = TextField::new(cx, t(placeholder))
            .with_identity(debug, t(aria))
            .without_icon()
            .with_font_size(theme::scaled_font(theme::FONT_SM));
        field.set_text(value.to_string(), cx);
        field
    })
}

impl Databases {
    pub(crate) fn new(cx: &mut Context<Workspace>) -> Self {
        let search = cx.new(|cx| {
            TextField::new(cx, t("Search"))
                .with_identity("databases-search", t("Search databases"))
                .with_font_size(theme::scaled_font(theme::FONT_SM))
        });
        let make = |cx: &mut Context<Workspace>,
                    debug: &'static str,
                    aria: &'static str,
                    placeholder: &'static str| {
            text_field(cx, debug, aria, placeholder, "")
        };
        let game_filter_fields = GameFilterFields {
            player1: make(cx, "db-filter-player1", "Player 1", "Player 1"),
            player2: make(cx, "db-filter-player2", "Player 2", "Player 2"),
            elo1_min: make(cx, "db-filter-elo1-min", "Player 1 minimum ELO", "0"),
            elo1_max: make(cx, "db-filter-elo1-max", "Player 1 maximum ELO", "4000"),
            elo2_min: make(cx, "db-filter-elo2-min", "Player 2 minimum ELO", "0"),
            elo2_max: make(cx, "db-filter-elo2-max", "Player 2 maximum ELO", "4000"),
            event: make(cx, "db-filter-event", "Tournament or event", "Event"),
            from: make(cx, "db-filter-from", "From date", "From"),
            to: make(cx, "db-filter-to", "To date", "To"),
            position: make(cx, "db-filter-fen", "Position FEN", "FEN"),
        };
        let player_filter_fields = PlayerFilterFields {
            min_elo: make(cx, "db-player-filter-min", "Minimum ELO", "Min ELO"),
            max_elo: make(cx, "db-player-filter-max", "Maximum ELO", "Max ELO"),
        };
        let players_search = cx.new(|cx| {
            TextField::new(cx, t("Search"))
                .with_identity("db-players-search", t("Search players"))
                .with_font_size(theme::scaled_font(theme::FONT_SM))
        });
        let tournaments_search = cx.new(|cx| {
            TextField::new(cx, t("Search"))
                .with_identity("db-tournaments-search", t("Search events"))
                .with_font_size(theme::scaled_font(theme::FONT_SM))
        });
        let (explorer_http, explorer_policy): (Arc<dyn HttpClient>, NetworkPolicy) =
            match explorer_mock_http() {
                Some(http) => (http, NetworkPolicy::none()),
                None => (Arc::new(ReqwestHttpClient::new()), NetworkPolicy::default()),
            };
        let explorer_network_enabled = true;
        let explorer = build_explorer_client(
            explorer_http.clone(),
            explorer_policy.clone(),
            explorer_network_enabled,
        );
        Self {
            service: Arc::new(DatabaseService::new()),
            profile_dir: None,
            state: DatabaseProfileState::default(),
            entries: Vec::new(),
            list_generation: 0,
            list_loading: false,
            search,
            selected: None,
            reference: None,
            error: String::new(),
            message: String::new(),
            add_open: false,
            add_tab: AddTab::Web,
            add_files: Vec::new(),
            add_error: String::new(),
            catalog_entries: Vec::new(),
            catalog_loading: false,
            catalog_error: String::new(),
            catalog_generation: 0,
            catalog_cancel: None,
            downloads: BTreeMap::new(),
            download_errors: BTreeMap::new(),
            catalog_job_counter: 0,
            add_title: text_field(cx, "db-add-title", "Database name", "Name", ""),
            add_description: text_field(
                cx,
                "db-add-description",
                "Database description",
                "Description",
                "",
            ),
            edit_title: text_field(cx, "db-edit-title", "Database name", "Name", ""),
            edit_description: text_field(
                cx,
                "db-edit-description",
                "Database description",
                "Description",
                "",
            ),
            merge_player1: text_field(cx, "db-merge-player1", "Player 1", "Player 1", ""),
            merge_player2: text_field(cx, "db-merge-player2", "Player 2", "Player 2", ""),
            job: None,
            job_counter: 0,
            #[cfg(test)]
            cancel_after_games: None,
            delete_confirm: None,
            delete_game_confirm: None,
            game_filter_fields,
            filter_sides: Sides::WhiteBlack,
            filter_outcome: None,
            filter_position: None,
            position_editor: PositionEditorState {
                open: false,
                selected_piece: None,
            },
            scoutfish: None,
            player_filter_fields,
            players_search,
            tournaments_search,
            view: None,
            player_card: crate::player_card::PlayerCardState::default(),
            collection_dialog: None,
            panel: DatabasePanelState::default(),
            panel_options: StoredPanelOptions::default(),
            panel_fields: PanelOptionFields::new(cx),
            panel_reference_open: false,
            explorer_http,
            explorer_policy,
            explorer_network_enabled,
            explorer,
            game_scroll: UniformListScrollHandle::new(),
            player_scroll: UniformListScrollHandle::new(),
            tournament_scroll: UniformListScrollHandle::new(),
        }
    }
}

fn format_number(value: i32) -> String {
    let negative = value < 0;
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if negative { format!("-{out}") } else { out }
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["Bytes", "KB", "MB", "GB", "TB"];
    if bytes == 0 {
        return "0 Bytes".to_string();
    }
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024. && unit < UNITS.len() - 1 {
        value /= 1024.;
        unit += 1;
    }
    format!("{:.2} {}", value, UNITS[unit])
}

/// Upper bound used when a maximum ELO is left empty. Engine games go well
/// beyond 3000.
const MAX_ELO: i32 = 4000;

fn outcome_text(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::WhiteWin => "1-0",
        Outcome::BlackWin => "0-1",
        Outcome::Draw => "1/2-1/2",
        Outcome::Unknown => "*",
    }
}

fn result_display(outcome: &Outcome) -> &'static str {
    match outcome {
        Outcome::WhiteWin => "1–0",
        Outcome::BlackWin => "0–1",
        Outcome::Draw => "½–½",
        Outcome::Unknown => "*",
    }
}

fn sides_label(sides: &Sides) -> &'static str {
    match sides {
        Sides::WhiteBlack => "White / Black",
        Sides::BlackWhite => "Black / White",
        Sides::Any => "Any",
    }
}

fn outcome_cycle(current: &Option<String>) -> Option<String> {
    match current.as_deref() {
        None => Some("1-0".into()),
        Some("1-0") => Some("0-1".into()),
        Some("0-1") => Some("1/2-1/2".into()),
        _ => None,
    }
}

fn outcome_cycle_label(value: &Option<String>) -> String {
    match value.as_deref() {
        None => t("Any result").to_string(),
        Some("1-0") => "1–0".to_string(),
        Some("0-1") => "0–1".to_string(),
        Some("1/2-1/2") => "½–½".to_string(),
        Some(other) => other.to_string(),
    }
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        "database".into()
    } else {
        trimmed
    }
}

fn normalize_date(value: &str) -> Result<Option<String>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let normalized = value.replace('-', ".");
    let parts: Vec<&str> = normalized.split('.').collect();
    if parts.len() == 3
        && parts[0].len() == 4
        && parts[1].len() == 2
        && parts[2].len() == 2
        && parts
            .iter()
            .all(|part| part.chars().all(|ch| ch.is_ascii_digit()))
    {
        Ok(Some(normalized))
    } else {
        Err(t("Use dates in YYYY-MM-DD format.").to_string())
    }
}

fn parse_elo_range(min: &str, max: &str) -> Result<Option<(i32, i32)>, String> {
    let min = min.trim();
    let max = max.trim();
    let min = if min.is_empty() {
        0
    } else {
        min.parse::<i32>()
            .map_err(|_| t("Invalid ELO range").to_string())?
    };
    let max = if max.is_empty() {
        MAX_ELO
    } else {
        max.parse::<i32>()
            .map_err(|_| t("Invalid ELO range").to_string())?
    };
    if min < 0 || max < 0 || min > max {
        return Err(t("Invalid ELO range").to_string());
    }
    if min == 0 && max == MAX_ELO {
        Ok(None)
    } else {
        Ok(Some((min, max)))
    }
}

fn pgn_for_game(game: &NormalizedGame) -> String {
    let mut tags: Vec<(&str, String)> = Vec::new();
    tags.push((
        "Event",
        if game.event.trim().is_empty() {
            "?".into()
        } else {
            game.event.clone()
        },
    ));
    tags.push((
        "Site",
        if game.site.trim().is_empty() {
            "?".into()
        } else {
            game.site.clone()
        },
    ));
    tags.push((
        "Date",
        game.date
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "????.??.??".into()),
    ));
    if let Some(round) = &game.round
        && !round.trim().is_empty()
    {
        tags.push(("Round", round.clone()));
    }
    tags.push((
        "White",
        if game.white.trim().is_empty() {
            "?".into()
        } else {
            game.white.clone()
        },
    ));
    tags.push((
        "Black",
        if game.black.trim().is_empty() {
            "?".into()
        } else {
            game.black.clone()
        },
    ));
    tags.push(("Result", outcome_text(&game.result).to_string()));
    if let Some(elo) = game.white_elo
        && elo > 0
    {
        tags.push(("WhiteElo", elo.to_string()));
    }
    if let Some(elo) = game.black_elo
        && elo > 0
    {
        tags.push(("BlackElo", elo.to_string()));
    }
    if let Some(time_control) = &game.time_control
        && !time_control.trim().is_empty()
    {
        tags.push(("TimeControl", time_control.clone()));
    }
    if game.fen != DEFAULT_FEN {
        tags.push(("SetUp", "1".into()));
        tags.push(("FEN", game.fen.clone()));
    }
    if let Some(other) = &game.other {
        for key in ["WhiteTitle", "BlackTitle"] {
            if let Some(value) = other.get(key)
                && !value.trim().is_empty()
            {
                tags.push((key, value.clone()));
            }
        }
    }
    let mut pgn = String::new();
    for (name, value) in tags {
        pgn.push('[');
        pgn.push_str(name);
        pgn.push_str(" \"");
        for ch in value.chars() {
            if ch == '\\' || ch == '"' {
                pgn.push('\\');
            }
            pgn.push(ch);
        }
        pgn.push_str("\"]\n");
    }
    pgn.push('\n');
    let moves = game.moves.trim();
    pgn.push_str(moves);
    if !moves.is_empty() {
        pgn.push(' ');
    }
    pgn.push_str(outcome_text(&game.result));
    pgn.push('\n');
    pgn
}

fn tree_from_game(game: &NormalizedGame) -> Result<Tree, String> {
    Tree::parse(&pgn_for_game(game)).map_err(|error| error.to_string())
}

fn select_mainline_end(tree: &mut Tree) {
    loop {
        let next = tree.nodes()[tree.current()].children.first().copied();
        match next {
            Some(child) => tree.select(child),
            None => break,
        }
    }
}

pub(crate) fn db_error_text(error: &DbError) -> String {
    match error {
        DbError::Cancelled => t("Operation cancelled").to_string(),
        other => {
            let message = other.to_string();
            let lower = message.to_ascii_lowercase();
            if lower.contains("aixchess")
                || lower.contains("match_fen")
                || lower.contains("matches_fen")
                || lower.contains("next_move_at_fen")
                || lower.contains("extension")
            {
                format!(
                    "{} {message}",
                    t(
                        "Position search needs the AIX extension, which is not available on this platform."
                    )
                )
            } else {
                message
            }
        }
    }
}

fn ensure_pgn_path(path: PathBuf) -> PathBuf {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pgn"))
    {
        path
    } else {
        let mut value = path.into_os_string();
        value.push(".pgn");
        PathBuf::from(value)
    }
}

fn tournament_leaderboard(games: &[NormalizedGame]) -> Vec<(String, f64)> {
    let mut points: BTreeMap<String, f64> = BTreeMap::new();
    let points_for = |game: &NormalizedGame, player: &str| -> f64 {
        let white = game.white == player;
        match (&game.result, white) {
            (Outcome::WhiteWin, true) | (Outcome::BlackWin, false) => 1.0,
            (Outcome::WhiteWin, false) | (Outcome::BlackWin, true) => 0.0,
            (Outcome::Draw, _) => 0.5,
            (Outcome::Unknown, _) => 0.0,
        }
    };
    for game in games {
        if !game.white.trim().is_empty() {
            *points.entry(game.white.clone()).or_default() += points_for(game, &game.white);
        }
        if !game.black.trim().is_empty() {
            *points.entry(game.black.clone()).or_default() += points_for(game, &game.black);
        }
    }
    let mut rows: Vec<(String, f64)> = points.into_iter().collect();
    rows.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    });
    rows
}

impl Workspace {
    #[cfg(test)]
    pub(crate) fn configure_database_extension(&mut self, path: PathBuf) {
        self.databases.service = Arc::new(DatabaseService {
            runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .thread_name("ec-db")
                .enable_all()
                .build()
                .expect("failed to create database runtime"),
            db: DbService::with_extension_path(path.clone()),
            extension: Some(path),
            extension_error: None,
        });
    }

    #[cfg(test)]
    pub(crate) fn configure_database_panel_http(
        &mut self,
        http: Arc<dyn HttpClient>,
        policy: NetworkPolicy,
    ) {
        self.databases.explorer_http = http.clone();
        self.databases.explorer_policy = policy.clone();
        self.databases.explorer =
            build_explorer_client(http, policy, self.databases.explorer_network_enabled);
    }

    fn database_dir(&self) -> Option<PathBuf> {
        self.databases
            .profile_dir
            .as_ref()
            .map(|dir| crate::files::directory_path(Some(dir), crate::files::DATABASES_DIR_KEY))
    }

    fn is_managed_path(&self, path: &Path) -> bool {
        let Some(dir) = self.database_dir() else {
            return false;
        };
        if path.starts_with(&dir) {
            return true;
        }
        match (path.canonicalize(), dir.canonicalize()) {
            (Ok(path), Ok(dir)) => path.starts_with(dir),
            _ => false,
        }
    }

    fn persist_database_state(&mut self) {
        let Some(dir) = self.databases.profile_dir.clone() else {
            return;
        };
        self.databases.state.reference = self.databases.reference.clone();
        let _ = std::fs::create_dir_all(&dir);
        match serde_json::to_vec_pretty(&self.databases.state) {
            Ok(bytes) => {
                if let Err(error) = std::fs::write(dir.join(STATE_FILE), bytes) {
                    self.databases.error = format!("{}: {error}", t("Database storage error"));
                }
            }
            Err(error) => {
                self.databases.error = format!("{}: {error}", t("Database storage error"));
            }
        }
    }

    fn fill_edit_fields(&mut self, entry: &DatabaseEntry, cx: &mut Context<Self>) {
        let title = entry.title();
        let description = entry
            .info
            .as_ref()
            .map(|info| info.description.clone())
            .unwrap_or_default();
        self.databases
            .edit_title
            .update(cx, |field, cx| field.set_text(title, cx));
        self.databases
            .edit_description
            .update(cx, |field, cx| field.set_text(description, cx));
        self.databases
            .merge_player1
            .update(cx, |field, cx| field.set_text(String::new(), cx));
        self.databases
            .merge_player2
            .update(cx, |field, cx| field.set_text(String::new(), cx));
    }

    pub(crate) fn load_database_state_from_dir(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.databases.profile_dir = Some(dir.clone());
        if let Some(managed) = self.database_dir() {
            let _ = std::fs::create_dir_all(managed);
        }
        if let Ok(bytes) = std::fs::read(dir.join(STATE_FILE)) {
            match serde_json::from_slice::<DatabaseProfileState>(&bytes) {
                Ok(state) => self.databases.state = state,
                Err(error) => {
                    self.databases.error = format!("{}: {error}", t("Database settings invalid"));
                }
            }
        }
        self.databases.reference = self.databases.state.reference.clone();
        self.load_database_panel_options_from_dir(&dir, cx);
        self.databases.explorer = build_explorer_client(
            self.databases.explorer_http.clone(),
            self.databases.explorer_policy.clone(),
            self.databases.explorer_network_enabled,
        );
        self.refresh_database_list(cx);
        cx.notify();
    }

    pub(crate) fn refresh_database_list(&mut self, cx: &mut Context<Self>) {
        let managed_dir = self.database_dir();
        let mut paths: Vec<PathBuf> = Vec::new();
        if let Some(dir) = &managed_dir
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            let mut found: Vec<PathBuf> = entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension().is_some_and(|ext| {
                        ext.eq_ignore_ascii_case("duckdb") || ext.eq_ignore_ascii_case("db3")
                    })
                })
                .collect();
            found.sort();
            paths.extend(found);
        }
        for path in &self.databases.state.opened {
            if !paths.contains(path) {
                paths.push(path.clone());
            }
        }
        paths.sort();
        paths.dedup();
        let generation = {
            self.databases.list_generation += 1;
            self.databases.list_loading = true;
            self.databases.list_generation
        };
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        // Databases outside the GPUI profile belong to the user or the Tauri
        // app: DuckDB opens them read-only, so no code path can change them.
        for path in &paths {
            let managed = managed_dir
                .as_ref()
                .is_some_and(|dir| path.starts_with(dir));
            if let Err(error) = db.set_read_only(path, !managed) {
                self.databases.error = db_error_text(&error);
            }
        }
        let managed_dir_for_task = managed_dir.clone();
        spawn_db_future(
            cx,
            &service,
            async move {
                let mut entries = Vec::new();
                for path in paths {
                    let managed = managed_dir_for_task
                        .as_ref()
                        .is_some_and(|dir| path.starts_with(dir));
                    match db.get_db_info(path.clone()).await {
                        Ok(info) => entries.push(DatabaseEntry {
                            path,
                            info: Some(info),
                            error: String::new(),
                            managed,
                        }),
                        Err(error) => entries.push(DatabaseEntry {
                            path,
                            info: None,
                            error: db_error_text(&error),
                            managed,
                        }),
                    }
                }
                (generation, entries)
            },
            |view, (generation, entries), cx| {
                if view.databases.list_generation != generation {
                    return;
                }
                view.databases.list_loading = false;
                view.databases.entries = entries;
                if let Some(selected) = view.databases.selected.clone()
                    && !view
                        .databases
                        .entries
                        .iter()
                        .any(|entry| entry.path == selected)
                {
                    view.databases.selected = None;
                }
                if let Some(reference) = view.databases.reference.clone()
                    && !view
                        .databases
                        .entries
                        .iter()
                        .any(|entry| entry.path == reference && entry.ready().is_some())
                {
                    view.databases.reference = None;
                    view.persist_database_state();
                }
                if let Some(entry) = view.databases.selected.clone().and_then(|selected| {
                    view.databases
                        .entries
                        .iter()
                        .find(|entry| entry.path == selected)
                        .cloned()
                }) {
                    view.fill_edit_fields(&entry, cx);
                }
            },
        );
    }

    pub(crate) fn show_databases_page(&mut self, cx: &mut Context<Self>) {
        self.page = Page::Databases;
        self.refresh_database_list(cx);
        cx.notify();
    }

    pub(crate) fn database_open_add_dialog(&mut self, cx: &mut Context<Self>) {
        if self.databases.job.is_some() {
            return;
        }
        self.databases.add_open = true;
        self.databases.add_tab = AddTab::Web;
        self.databases.add_error.clear();
        self.databases.add_files.clear();
        self.databases
            .add_title
            .update(cx, |field, cx| field.set_text(String::new(), cx));
        self.databases
            .add_description
            .update(cx, |field, cx| field.set_text(String::new(), cx));
        if self.databases.catalog_entries.is_empty() || !self.databases.catalog_error.is_empty() {
            self.database_fetch_catalog(cx);
        }
        cx.notify();
    }

    pub(crate) fn database_close_add_dialog(&mut self, cx: &mut Context<Self>) {
        if self.databases.job.is_some() {
            return;
        }
        self.databases.add_open = false;
        self.databases.add_error.clear();
        if let Some(cancel) = self.databases.catalog_cancel.take() {
            cancel.cancel();
        }
        self.databases.catalog_generation += 1;
        self.databases.catalog_loading = false;
        cx.notify();
    }

    fn database_add_dialog_tab(&mut self, tab: AddTab, cx: &mut Context<Self>) {
        self.databases.add_tab = tab;
        self.databases.add_error.clear();
        if tab == AddTab::Web
            && !self.databases.catalog_loading
            && (self.databases.catalog_entries.is_empty()
                || !self.databases.catalog_error.is_empty())
        {
            self.database_fetch_catalog(cx);
        }
        cx.notify();
    }

    fn database_fetch_catalog(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.databases.catalog_cancel.take() {
            cancel.cancel();
        }
        self.databases.catalog_generation += 1;
        let generation = self.databases.catalog_generation;
        self.databases.catalog_loading = true;
        self.databases.catalog_error.clear();
        let cancel = CatalogCancelToken::new();
        self.databases.catalog_cancel = Some(cancel.clone());
        let client = self.catalog.client();
        catalog::spawn_task(
            cx,
            &self.catalog,
            async move { client.fetch_databases(&cancel).await },
            move |view, result, cx| {
                if view.databases.catalog_generation != generation {
                    return;
                }
                view.databases.catalog_loading = false;
                match result {
                    Ok(entries) => {
                        view.databases.catalog_entries = entries;
                        view.databases.catalog_error.clear();
                    }
                    Err(_) => {
                        view.databases.catalog_error =
                            t("Couldn't load the list of downloads").to_string();
                    }
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    pub(crate) fn database_catalog_retry(&mut self, cx: &mut Context<Self>) {
        self.database_fetch_catalog(cx);
    }

    fn database_catalog_installed(&self, entry: &DatabaseCatalogEntry) -> bool {
        if let Some(dir) = self.database_dir()
            && database_target_path(&dir, &entry.title).exists()
        {
            return true;
        }
        let filename = format!("{}.duckdb", entry.title);
        self.databases.entries.iter().any(|database| {
            database.info.as_ref().is_some_and(|info| {
                !info.needs_conversion && (info.title == entry.title || info.filename == filename)
            })
        })
    }

    pub(crate) fn database_install_catalog(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.databases.downloads.contains_key(&index) {
            return;
        }
        let Some(entry) = self.databases.catalog_entries.get(index).cloned() else {
            return;
        };
        let Some(dir) = self.database_dir() else {
            self.databases
                .download_errors
                .insert(index, t("Profile directory is unavailable.").to_string());
            cx.notify();
            return;
        };
        if let Err(error) = catalog::ensure_dir(&dir) {
            self.databases.download_errors.insert(index, error);
            cx.notify();
            return;
        }
        if database_target_path(&dir, &entry.title).exists() {
            cx.notify();
            return;
        }
        self.databases.download_errors.remove(&index);
        self.databases.catalog_job_counter += 1;
        let generation = self.databases.catalog_job_counter;
        let cancel = CatalogCancelToken::new();
        self.databases.downloads.insert(
            index,
            InstallJob {
                phase: CatalogPhase::Downloading { percent: None },
                cancel: cancel.clone(),
                generation,
            },
        );
        let client = self.catalog.client();
        let id = format!("db_{index}");
        catalog::spawn_install(
            cx,
            &self.catalog,
            cancel,
            move |sink, token| async move {
                client
                    .install_database(&id, &entry, &dir, &*sink, &ec_accounts::NoopLogSink, &token)
                    .await
            },
            move |view, event| {
                if let Some(job) = view.databases.downloads.get_mut(&index)
                    && job.generation == generation
                {
                    catalog::apply_progress(job, &event);
                }
            },
            move |view, result, cx| {
                let matches = view
                    .databases
                    .downloads
                    .get(&index)
                    .is_some_and(|job| job.generation == generation);
                if !matches {
                    return;
                }
                view.databases.downloads.remove(&index);
                match result {
                    Ok(path) => {
                        view.databases.download_errors.remove(&index);
                        view.databases.selected = Some(path);
                        view.refresh_database_list(cx);
                    }
                    Err(error) => match catalog::catalog_error_text(&error) {
                        Some(message) => {
                            view.databases.download_errors.insert(index, message);
                        }
                        None => {
                            view.databases.download_errors.remove(&index);
                        }
                    },
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    pub(crate) fn database_cancel_catalog_install(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(job) = self.databases.downloads.remove(&index) {
            job.cancel.cancel();
        }
        self.databases.download_errors.remove(&index);
        cx.notify();
    }

    pub(crate) fn database_pick_pgn_files(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Select PGN files").into()),
        });
        cx.spawn(async move |this, cx| {
            let result = paths.await;
            this.update(cx, |view, cx| match result {
                Ok(Ok(Some(paths))) => {
                    if !paths.is_empty() {
                        view.databases.add_files = paths.clone();
                        let title = view.databases.add_title.read(cx).text();
                        if title.trim().is_empty()
                            && let Some(first) = paths.first()
                        {
                            let name = first
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let lower = name.to_ascii_lowercase();
                            let trimmed =
                                if lower.ends_with(".pgn.zst") || lower.ends_with(".pgn.bz2") {
                                    &name[..name.len() - 8]
                                } else if lower.ends_with(".pgn") {
                                    &name[..name.len() - 4]
                                } else {
                                    name.as_str()
                                };
                            let title = trimmed.replace(['_', '-'], " ").trim().to_string();
                            let mut chars = title.chars();
                            let title = match chars.next() {
                                Some(first) => {
                                    format!("{}{}", first.to_uppercase(), chars.as_str())
                                }
                                None => title,
                            };
                            view.databases.add_title.update(cx, |field, cx| {
                                field.set_text(title, cx);
                            });
                        }
                    }
                    view.databases.add_error.clear();
                    cx.notify();
                }
                Ok(Err(error)) => {
                    view.databases.add_error =
                        format!("{}: {error}", t("Could not open file picker"));
                    cx.notify();
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn database_pick_existing(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Open database file").into()),
        });
        cx.spawn(async move |this, cx| {
            let result = paths.await;
            this.update(cx, |view, cx| match result {
                Ok(Ok(Some(mut paths))) => {
                    if let Some(path) = paths.pop() {
                        view.database_add_existing(path, cx);
                    }
                }
                Ok(Err(error)) => {
                    view.databases.add_error =
                        format!("{}: {error}", t("Could not open file picker"));
                    cx.notify();
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn database_add_existing(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let extension_ok = path.extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("duckdb") || ext.eq_ignore_ascii_case("db3")
        });
        if !extension_ok {
            self.databases.add_error = t("Select a .duckdb or .db3 database file.").to_string();
            cx.notify();
            return;
        }
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let task_path = path.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.get_db_info(task_path).await },
            move |view, result, cx| match result {
                Ok(_info) => {
                    view.databases.add_error.clear();
                    let managed = view.is_managed_path(&path);
                    if !managed && !view.databases.state.opened.contains(&path) {
                        view.databases.state.opened.push(path.clone());
                    }
                    view.databases.selected = Some(path.clone());
                    view.databases.add_open = false;
                    view.persist_database_state();
                    view.refresh_database_list(cx);
                }
                Err(error) => {
                    view.databases.add_error = db_error_text(&error);
                }
            },
        );
        cx.notify();
    }

    fn unique_database_path(&self, source: &Path, extension: &str) -> Option<PathBuf> {
        let dir = self.database_dir()?;
        let _ = std::fs::create_dir_all(&dir);
        let stem = sanitize_filename(
            source
                .file_stem()
                .and_then(|value| value.to_str())
                .unwrap_or("database"),
        );
        let mut candidate = dir.join(format!("{stem}.{extension}"));
        let mut suffix = 1u32;
        while candidate.exists() {
            candidate = dir.join(format!("{stem} ({suffix}).{extension}"));
            suffix += 1;
        }
        Some(candidate)
    }

    pub(crate) fn database_start_import(&mut self, cx: &mut Context<Self>) {
        let title = self.databases.add_title.read(cx).text().trim().to_string();
        let description = self
            .databases
            .add_description
            .read(cx)
            .text()
            .trim()
            .to_string();
        let files = self.databases.add_files.clone();
        if title.is_empty() {
            self.databases.add_error = t("Name is required").to_string();
            cx.notify();
            return;
        }
        if files.is_empty() {
            self.databases.add_error = t("Path is required").to_string();
            cx.notify();
            return;
        }
        if self
            .databases
            .entries
            .iter()
            .filter_map(|entry| entry.info.as_ref())
            .any(|info| !info.needs_conversion && info.title == title)
        {
            self.databases.add_error = t("Name already used").to_string();
            cx.notify();
            return;
        }
        let Some(dir) = self.database_dir() else {
            self.databases.add_error = t("Database storage error").to_string();
            cx.notify();
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        let stem = sanitize_filename(&title);
        let mut dest = dir.join(format!("{stem}.duckdb"));
        let mut suffix = 1u32;
        while dest.exists() {
            dest = dir.join(format!("{stem} ({suffix}).duckdb"));
            suffix += 1;
        }
        self.databases.add_error.clear();
        let description_opt = if description.is_empty() {
            None
        } else {
            Some(description)
        };
        self.start_import_job(files, dest, title, description_opt, cx);
    }

    #[cfg(test)]
    pub(crate) fn database_start_import_files(
        &mut self,
        files: Vec<PathBuf>,
        title: String,
        description: String,
        cx: &mut Context<Self>,
    ) {
        let title = title.trim().to_string();
        if title.is_empty() {
            self.databases.add_error = t("Name is required").to_string();
            cx.notify();
            return;
        }
        if files.is_empty() {
            self.databases.add_error = t("Path is required").to_string();
            cx.notify();
            return;
        }
        let Some(dir) = self.database_dir() else {
            self.databases.add_error = t("Database storage error").to_string();
            cx.notify();
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        let stem = sanitize_filename(&title);
        let mut dest = dir.join(format!("{stem}.duckdb"));
        let mut suffix = 1u32;
        while dest.exists() {
            dest = dir.join(format!("{stem} ({suffix}).duckdb"));
            suffix += 1;
        }
        self.databases.add_error.clear();
        let description_opt = if description.trim().is_empty() {
            None
        } else {
            Some(description.trim().to_string())
        };
        self.start_import_job(files, dest, title, description_opt, cx);
    }

    fn start_import_job(
        &mut self,
        files: Vec<PathBuf>,
        dest: PathBuf,
        title: String,
        description: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let job_id = {
            self.databases.job_counter += 1;
            self.databases.job_counter
        };
        let token = CancelToken::new();
        let label = files
            .first()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| title.clone());
        self.databases.job = Some(DatabaseJob {
            id: job_id,
            kind: JobKind::Import { dest: dest.clone() },
            label,
            cancel: token.clone(),
            cancelling: false,
            progress_games: 0,
            progress_elapsed: 0,
            progress_name: None,
            _temp_dir: None,
        });
        #[cfg(test)]
        let cancel_after = self.databases.cancel_after_games.take();
        #[cfg(not(test))]
        let cancel_after: Option<u32> = None;
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let dest_task = dest.clone();
        let title_task = title.clone();
        spawn_progress_task(
            cx,
            &service,
            token,
            cancel_after,
            move |sink, cancel| async move {
                db.convert_pgn(
                    files,
                    dest_task,
                    None,
                    title_task,
                    description,
                    sink,
                    cancel,
                )
                .await
            },
            move |view, event| {
                if let Some(job) = &mut view.databases.job
                    && job.id == job_id
                    && let DbProgressEvent::Convert {
                        games,
                        elapsed,
                        name,
                    } = event
                {
                    job.progress_games = games;
                    job.progress_elapsed = elapsed;
                    if name.is_some() {
                        job.progress_name = name;
                    }
                }
            },
            move |view, result, cx| {
                let outcome = match result {
                    Ok(()) => JobOutcome::Done,
                    Err(DbError::Cancelled) => JobOutcome::Cancelled,
                    Err(error) => JobOutcome::Failed(db_error_text(&error)),
                };
                view.finish_database_job(job_id, outcome, cx);
            },
        );
        cx.notify();
    }

    pub(crate) fn database_convert_legacy(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.databases.job.is_some() {
            return;
        }
        let Some(dest) = self.unique_database_path(&path, "duckdb") else {
            self.databases.error = t("Database storage error").to_string();
            cx.notify();
            return;
        };
        let temp_dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(error) => {
                self.databases.error = format!("{}: {error}", t("Database error"));
                cx.notify();
                return;
            }
        };
        let copy_path = temp_dir.path().join("legacy-copy.db3");
        let job_id = {
            self.databases.job_counter += 1;
            self.databases.job_counter
        };
        let token = CancelToken::new();
        let label = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.databases.job = Some(DatabaseJob {
            id: job_id,
            kind: JobKind::Legacy { dest: dest.clone() },
            label,
            cancel: token.clone(),
            cancelling: false,
            progress_games: 0,
            progress_elapsed: 0,
            progress_name: None,
            _temp_dir: Some(temp_dir),
        });
        self.databases.add_open = false;
        #[cfg(test)]
        let cancel_after = self.databases.cancel_after_games.take();
        #[cfg(not(test))]
        let cancel_after: Option<u32> = None;
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let source_task = path.clone();
        let dest_task = dest.clone();
        spawn_progress_task(
            cx,
            &service,
            token,
            cancel_after,
            move |sink, cancel| async move {
                let copy_for_task = copy_path.clone();
                tokio::task::spawn_blocking(move || std::fs::copy(&source_task, &copy_for_task))
                    .await
                    .map_err(|error| DbError::Io(std::io::Error::other(error.to_string())))?
                    .map_err(DbError::Io)?;
                db.convert_legacy_database(copy_path, dest_task, sink, cancel)
                    .await
            },
            move |view, event| {
                if let Some(job) = &mut view.databases.job
                    && job.id == job_id
                    && let DbProgressEvent::Convert {
                        games,
                        elapsed,
                        name,
                    } = event
                {
                    job.progress_games = games;
                    job.progress_elapsed = elapsed;
                    if name.is_some() {
                        job.progress_name = name;
                    }
                }
            },
            move |view, result, cx| {
                let outcome = match result {
                    Ok(()) => JobOutcome::Done,
                    Err(DbError::Cancelled) => JobOutcome::Cancelled,
                    Err(error) => JobOutcome::Failed(db_error_text(&error)),
                };
                view.finish_database_job(job_id, outcome, cx);
            },
        );
        cx.notify();
    }

    pub(crate) fn database_cancel_job(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &mut self.databases.job {
            job.cancel.cancel();
            job.cancelling = true;
            cx.notify();
        }
    }

    fn finish_database_job(&mut self, id: u64, outcome: JobOutcome, cx: &mut Context<Self>) {
        let Some(job) = self.databases.job.take() else {
            return;
        };
        if job.id != id {
            self.databases.job = Some(job);
            return;
        }
        let dest = match &job.kind {
            JobKind::Import { dest } | JobKind::Legacy { dest } | JobKind::AddGames { dest } => {
                dest.clone()
            }
        };
        match outcome {
            JobOutcome::Done => {
                let games = job.progress_games;
                match &job.kind {
                    JobKind::Import { .. } => {
                        self.databases.selected = Some(dest);
                        self.databases.add_open = false;
                        self.databases.error.clear();
                        self.databases.message = format!("{} {games}", t("Imported games:"));
                    }
                    JobKind::Legacy { .. } => {
                        self.databases.selected = Some(dest);
                        self.databases.add_open = false;
                        self.databases.error.clear();
                        self.databases.message = t("Database converted").to_string();
                    }
                    JobKind::AddGames { .. } => {
                        self.databases.error.clear();
                        self.databases.message = format!("{} {games}", t("Added games:"));
                    }
                }
                self.refresh_database_list(cx);
            }
            JobOutcome::Cancelled => {
                if dest.exists() {
                    self.databases.selected = Some(dest);
                }
                self.databases.add_open = false;
                self.databases.error = t("Import cancelled.").to_string();
                self.refresh_database_list(cx);
            }
            JobOutcome::Failed(error) => {
                self.databases.add_open = false;
                self.databases.error = format!("{}: {error}", t("Database error"));
                self.refresh_database_list(cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn database_select_entry(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.databases.selected = Some(path.clone());
        if let Some(entry) = self
            .databases
            .entries
            .iter()
            .find(|entry| entry.path == path)
            .cloned()
        {
            self.fill_edit_fields(&entry, cx);
        }
        cx.notify();
    }

    pub(crate) fn database_set_reference(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if let Some(path) = &path
            && !self
                .databases
                .entries
                .iter()
                .any(|entry| entry.path == *path && entry.ready().is_some())
        {
            return;
        }
        self.databases.reference = path;
        self.persist_database_state();
        self.sync_database_panel(cx);
        cx.notify();
    }

    fn readonly_error(&mut self) -> bool {
        self.databases.error =
            t("This database was opened read-only outside the GPUI profile.").to_string();
        true
    }

    pub(crate) fn database_save_info(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.databases.selected.clone() else {
            return;
        };
        if !self.is_managed_path(&path) && self.readonly_error() {
            cx.notify();
            return;
        }
        let title = self.databases.edit_title.read(cx).text().trim().to_string();
        if title.is_empty() {
            self.databases.error = t("Name is required").to_string();
            cx.notify();
            return;
        }
        let description = self.databases.edit_description.read(cx).text();
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.edit_db_info(path, Some(title), Some(description)).await },
            |view, result, cx| match result {
                Ok(()) => {
                    view.databases.error.clear();
                    view.databases.message = t("Database info saved").to_string();
                    view.refresh_database_list(cx);
                }
                Err(error) => {
                    view.databases.error = format!("{}: {error}", t("Database error"));
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn database_compact(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.is_managed_path(&path) && self.readonly_error() {
            cx.notify();
            return;
        }
        let has_open = self.documents.iter().any(|doc| {
            doc.read(cx)
                .database
                .as_ref()
                .is_some_and(|origin| origin.path == path)
        });
        if has_open {
            self.databases.error =
                t("Close games opened from this database before compacting it.").to_string();
            cx.notify();
            return;
        }
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.compact_database(path).await },
            |view, result, cx| match result {
                Ok(()) => {
                    view.databases.error.clear();
                    view.databases.message = t("Database compacted").to_string();
                    view.refresh_database_list(cx);
                }
                Err(error) => {
                    view.databases.error = format!("{}: {error}", t("Database error"));
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn database_remove_duplicates(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.is_managed_path(&path) && self.readonly_error() {
            cx.notify();
            return;
        }
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.delete_duplicated_games(path).await },
            |view, result, cx| match result {
                Ok(()) => {
                    view.databases.error.clear();
                    view.databases.message = t("Duplicate games removed").to_string();
                    view.refresh_database_list(cx);
                    view.reload_current_view(cx);
                }
                Err(error) => {
                    view.databases.error = format!("{}: {error}", t("Database error"));
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn database_remove_empty(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.is_managed_path(&path) && self.readonly_error() {
            cx.notify();
            return;
        }
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.delete_empty_games(path).await },
            |view, result, cx| match result {
                Ok(()) => {
                    view.databases.error.clear();
                    view.databases.message = t("Empty games removed").to_string();
                    view.refresh_database_list(cx);
                    view.reload_current_view(cx);
                }
                Err(error) => {
                    view.databases.error = format!("{}: {error}", t("Database error"));
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn database_merge_players(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.is_managed_path(&path) && self.readonly_error() {
            cx.notify();
            return;
        }
        let player1 = self
            .databases
            .merge_player1
            .read(cx)
            .text()
            .trim()
            .to_string();
        let player2 = self
            .databases
            .merge_player2
            .read(cx)
            .text()
            .trim()
            .to_string();
        if player1.is_empty() || player2.is_empty() || player1 == player2 {
            self.databases.error = t("Enter two different player names.").to_string();
            cx.notify();
            return;
        }
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.merge_players(path, player1, player2).await },
            |view, result, cx| match result {
                Ok(()) => {
                    view.databases.error.clear();
                    view.databases.message = t("Players merged").to_string();
                    view.refresh_database_list(cx);
                    view.reload_current_view(cx);
                }
                Err(error) => {
                    view.databases.error = format!("{}: {error}", t("Database error"));
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn database_request_delete(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.is_managed_path(&path) && self.readonly_error() {
            cx.notify();
            return;
        }
        self.databases.delete_confirm = Some(path);
        cx.notify();
    }

    pub(crate) fn database_cancel_delete(&mut self, cx: &mut Context<Self>) {
        self.databases.delete_confirm = None;
        cx.notify();
    }

    pub(crate) fn database_confirm_delete(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.databases.delete_confirm.take() else {
            return;
        };
        if !self.is_managed_path(&path) && self.readonly_error() {
            cx.notify();
            return;
        }
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let path_task = path.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.delete_database(path_task).await },
            move |view, result, cx| match result {
                Ok(()) => {
                    view.databases.error.clear();
                    view.databases.message = t("Database deleted").to_string();
                    view.databases.state.opened.retain(|item| item != &path);
                    if view.databases.selected.as_ref() == Some(&path) {
                        view.databases.selected = None;
                        view.databases.view = None;
                    }
                    if view.databases.reference.as_ref() == Some(&path) {
                        view.databases.reference = None;
                    }
                    view.persist_database_state();
                    view.refresh_database_list(cx);
                }
                Err(error) => {
                    view.databases.error = format!("{}: {error}", t("Database error"));
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn database_add_games_picker(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.databases.job.is_some() {
            return;
        }
        if !self.is_managed_path(&path) && self.readonly_error() {
            cx.notify();
            return;
        }
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Select PGN files").into()),
        });
        cx.spawn(async move |this, cx| {
            let result = paths.await;
            this.update(cx, |view, cx| match result {
                Ok(Ok(Some(files))) if !files.is_empty() => {
                    view.database_add_games(path.clone(), files, cx);
                }
                Ok(Err(error)) => {
                    view.databases.error = format!("{}: {error}", t("Could not open file picker"));
                    cx.notify();
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn database_add_games(
        &mut self,
        path: PathBuf,
        files: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if !self.is_managed_path(&path) && self.readonly_error() {
            cx.notify();
            return;
        }
        if files.is_empty() || self.databases.job.is_some() {
            return;
        }
        let job_id = {
            self.databases.job_counter += 1;
            self.databases.job_counter
        };
        let token = CancelToken::new();
        let label = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.databases.job = Some(DatabaseJob {
            id: job_id,
            kind: JobKind::AddGames { dest: path.clone() },
            label,
            cancel: token.clone(),
            cancelling: false,
            progress_games: 0,
            progress_elapsed: 0,
            progress_name: None,
            _temp_dir: None,
        });
        #[cfg(test)]
        let cancel_after = self.databases.cancel_after_games.take();
        #[cfg(not(test))]
        let cancel_after: Option<u32> = None;
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let dest_task = path.clone();
        spawn_progress_task(
            cx,
            &service,
            token,
            cancel_after,
            move |sink, cancel| async move {
                db.convert_pgn(files, dest_task, None, String::new(), None, sink, cancel)
                    .await
            },
            move |view, event| {
                if let Some(job) = &mut view.databases.job
                    && job.id == job_id
                    && let DbProgressEvent::Convert {
                        games,
                        elapsed,
                        name,
                    } = event
                {
                    job.progress_games = games;
                    job.progress_elapsed = elapsed;
                    if name.is_some() {
                        job.progress_name = name;
                    }
                }
            },
            move |view, result, cx| {
                let outcome = match result {
                    Ok(()) => JobOutcome::Done,
                    Err(DbError::Cancelled) => JobOutcome::Cancelled,
                    Err(error) => JobOutcome::Failed(db_error_text(&error)),
                };
                view.finish_database_job(job_id, outcome, cx);
            },
        );
        cx.notify();
    }

    pub(crate) fn database_export_picker(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let folder = self
            .databases
            .profile_dir
            .clone()
            .or_else(std::env::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let suggested = path
            .file_stem()
            .map(|stem| format!("{}.pgn", stem.to_string_lossy()))
            .unwrap_or_else(|| "database.pgn".into());
        let prompt = cx.prompt_for_new_path(&folder, Some(&suggested));
        cx.spawn(async move |this, cx| {
            let result = prompt.await;
            this.update(cx, |view, cx| match result {
                Ok(Ok(Some(dest))) => {
                    view.export_database_to_pgn(path.clone(), dest, cx);
                }
                Ok(Err(error)) => {
                    view.databases.error = format!("{}: {error}", t("Export failed"));
                    cx.notify();
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn export_database_to_pgn(
        &mut self,
        file: PathBuf,
        dest: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let dest = ensure_pgn_path(dest);
        if dest.exists() {
            self.databases.error =
                t("Choose a new output file; existing files are not overwritten.").to_string();
            cx.notify();
            return;
        }
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let dest_task = dest.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.export_to_pgn(file, dest_task).await },
            move |view, result, _cx| match result {
                Ok(()) => {
                    view.databases.error.clear();
                    view.databases.message = format!("{} {}", t("Exported to"), dest.display());
                }
                Err(error) => {
                    view.databases.error = format!("{}: {error}", t("Export failed"));
                }
            },
        );
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn database_panel_player_filters(&self) -> (String, String) {
        (
            self.databases.panel.local.player1.clone(),
            self.databases.panel.local.player2.clone(),
        )
    }

    pub(crate) fn databases_player_card_state(&self) -> &crate::player_card::PlayerCardState {
        &self.databases.player_card
    }

    pub(crate) fn databases_player_card_state_mut(
        &mut self,
    ) -> &mut crate::player_card::PlayerCardState {
        &mut self.databases.player_card
    }

    /// Opens a new analysis tab with the Database panel filtered to this
    /// player's games (React OpeningsPanel "Open in analysis").
    pub(crate) fn database_open_player_openings(
        &mut self,
        player: String,
        white: bool,
        file: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if let Some(path) = file.clone()
            && self
                .databases
                .entries
                .iter()
                .any(|entry| entry.path == path && entry.ready().is_some())
        {
            self.databases.reference = Some(path);
            self.persist_database_state();
        }
        let mut doc = Document::new(Tree::default(), None, 0, None);
        doc.custom_title = Some(format!(
            "{player} {} Database",
            if white { "White" } else { "Black" }
        ));
        self.add_or_convert_new_tab(doc, cx);
        self.page = Page::Board;
        self.panel_tab = PanelTab::Database;
        let mut local = self.databases.panel.local.clone();
        local.player1 = if white { player.clone() } else { String::new() };
        local.player2 = if white { String::new() } else { player };
        local.outcome = None;
        local.sides = Sides::WhiteBlack;
        self.databases.panel.local = local.clone();
        self.databases.panel.source = DbPanelSource::Local;
        self.databases.panel.tab = DbPanelTab::Stats;
        let active = self.documents[self.game].clone();
        active.update(cx, |doc, _| {
            doc.database_source = DbPanelSource::Local;
            doc.database_tab = DbPanelTab::Stats;
            doc.database_local = local;
        });
        self.load_panel_local_fields(cx);
        self.databases.panel.reset_local();
        self.sync_database_panel(cx);
        self.mark_session_dirty(cx);
        cx.notify();
    }

    pub(crate) fn database_open_view(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(entry) = self
            .databases
            .entries
            .iter()
            .find(|entry| entry.path == path)
            .cloned()
        else {
            return;
        };
        if entry.ready().is_none() {
            return;
        }
        let title = entry.title();
        let managed = entry.managed;
        self.databases.selected = Some(path.clone());
        let filters_open = self
            .databases
            .state
            .filters_open
            .get(&path.to_string_lossy().into_owned())
            .copied()
            .unwrap_or(false);
        let mut view = DatabaseViewState::new(path, title, managed);
        view.filters_open = filters_open;
        self.databases.view = Some(view);
        self.reset_view_filters(cx);
        self.page = Page::DatabaseView;
        self.reload_games(cx);
        self.sync_database_panel(cx);
        cx.notify();
    }

    fn reset_view_filters(&mut self, cx: &mut Context<Self>) {
        for field in [
            &self.databases.game_filter_fields.player1,
            &self.databases.game_filter_fields.player2,
            &self.databases.game_filter_fields.elo1_min,
            &self.databases.game_filter_fields.elo1_max,
            &self.databases.game_filter_fields.elo2_min,
            &self.databases.game_filter_fields.elo2_max,
            &self.databases.game_filter_fields.event,
            &self.databases.game_filter_fields.from,
            &self.databases.game_filter_fields.to,
            &self.databases.game_filter_fields.position,
            &self.databases.player_filter_fields.min_elo,
            &self.databases.player_filter_fields.max_elo,
            &self.databases.players_search,
            &self.databases.tournaments_search,
        ] {
            field.update(cx, |field, cx| field.set_text(String::new(), cx));
        }
        self.databases.filter_sides = Sides::WhiteBlack;
        self.databases.filter_outcome = None;
        self.databases.filter_position = None;
        self.databases.position_editor.open = false;
        self.databases.position_editor.selected_piece = None;
        self.databases.scoutfish = None;
    }

    pub(crate) fn database_back_to_list(&mut self, cx: &mut Context<Self>) {
        self.databases.view = None;
        self.databases.collection_dialog = None;
        self.databases.delete_game_confirm = None;
        self.page = Page::Databases;
        self.refresh_database_list(cx);
        cx.notify();
    }

    fn database_select_view_tab(&mut self, tab: DbTab, cx: &mut Context<Self>) {
        let Some(view) = &mut self.databases.view else {
            return;
        };
        if view.tab == tab {
            return;
        }
        view.tab = tab;
        match tab {
            DbTab::Games => self.reload_games(cx),
            DbTab::Players => self.reload_players(cx),
            DbTab::Tournaments => self.reload_tournaments(cx),
        }
        cx.notify();
    }

    pub(crate) fn reload_current_view(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.databases.view.as_ref().map(|view| view.tab) else {
            return;
        };
        match tab {
            DbTab::Games => self.reload_games(cx),
            DbTab::Players => {
                self.reload_players(cx);
                if let Some(name) = self
                    .databases
                    .view
                    .as_ref()
                    .and_then(|view| view.selected_player_name.clone())
                {
                    self.start_player_info(name, cx);
                }
            }
            DbTab::Tournaments => {
                self.reload_tournaments(cx);
                if self
                    .databases
                    .view
                    .as_ref()
                    .is_some_and(|view| view.selected_tournament_name.is_some())
                {
                    self.reload_tournament_games(cx);
                }
            }
        }
    }

    fn database_game_query(&self, cx: &App) -> Result<GameQuery, String> {
        let Some(view) = self.databases.view.as_ref() else {
            return Err(t("No database selected").to_string());
        };
        let text = |field: &Entity<TextField>| field.read(cx).text().trim().to_string();
        let fields = &self.databases.game_filter_fields;
        let player1 = text(&fields.player1);
        let player2 = text(&fields.player2);
        let event = text(&fields.event);
        let range1 = parse_elo_range(&text(&fields.elo1_min), &text(&fields.elo1_max))?;
        let range2 = parse_elo_range(&text(&fields.elo2_min), &text(&fields.elo2_max))?;
        let start_date = normalize_date(&text(&fields.from))?;
        let end_date = normalize_date(&text(&fields.to))?;
        if let (Some(start), Some(end)) = (&start_date, &end_date)
            && start > end
        {
            return Err(t("The start date must be before the end date.").to_string());
        }
        Ok(GameQuery {
            options: Some(QueryOptions {
                skip_count: false,
                page: Some(view.games_page),
                page_size: Some(view.games_page_size),
                sort: view.games_sort.clone(),
                direction: view.games_direction.clone(),
            }),
            player1: (!player1.is_empty()).then_some(player1),
            player2: (!player2.is_empty()).then_some(player2),
            tournament: (!event.is_empty()).then_some(event),
            start_date,
            end_date,
            range1,
            range2,
            sides: Some(view.filter_sides.clone()),
            outcome: view.filter_outcome.clone(),
            position: match &self.databases.filter_position {
                Some(PositionFilter::Fen(fen)) => Some(PositionQueryJs {
                    fen: fen.clone(),
                    type_: "exact".into(),
                }),
                Some(PositionFilter::Scoutfish(json)) => Some(PositionQueryJs {
                    fen: json.clone(),
                    type_: "scoutfish".into(),
                }),
                None => None,
            },
            wanted_result: None,
        })
    }

    fn database_collection_query(&self, cx: &App) -> Result<GameQuery, String> {
        let mut query = self.database_game_query(cx)?;
        query.options = Some(QueryOptions {
            skip_count: true,
            page: None,
            page_size: None,
            sort: GameSort::Id,
            direction: SortDirection::Asc,
        });
        Ok(query)
    }

    pub(crate) fn database_apply_filters(&mut self, cx: &mut Context<Self>) {
        let position_text = self
            .databases
            .game_filter_fields
            .position
            .read(cx)
            .text()
            .trim()
            .to_string();
        if !position_text.is_empty()
            && let Err(error) = Tree::from_fen(&position_text)
        {
            if let Some(view) = &mut self.databases.view {
                view.games_error = format!("{}: {error}", t("Invalid FEN"));
            }
            cx.notify();
            return;
        }
        if !position_text.is_empty() {
            self.databases.filter_position = Some(PositionFilter::Fen(position_text));
        } else if matches!(self.databases.filter_position, Some(PositionFilter::Fen(_))) {
            self.databases.filter_position = None;
        }
        let Some(view) = &mut self.databases.view else {
            return;
        };
        view.games_error.clear();
        view.games_page = 1;
        view.selected_game = None;
        view.selected_game_id = None;
        view.preview_tree = None;
        view.games_selection = GameSelection::default();
        self.reload_games(cx);
        cx.notify();
    }

    pub(crate) fn database_cycle_sides(&mut self, cx: &mut Context<Self>) {
        self.databases.filter_sides = match self.databases.filter_sides {
            Sides::WhiteBlack => Sides::BlackWhite,
            Sides::BlackWhite => Sides::Any,
            Sides::Any => Sides::WhiteBlack,
        };
        if let Some(view) = &mut self.databases.view {
            view.filter_sides = self.databases.filter_sides.clone();
        }
        self.database_apply_filters(cx);
    }

    pub(crate) fn database_cycle_outcome(&mut self, cx: &mut Context<Self>) {
        self.databases.filter_outcome = outcome_cycle(&self.databases.filter_outcome);
        if let Some(view) = &mut self.databases.view {
            view.filter_outcome = self.databases.filter_outcome.clone();
        }
        self.database_apply_filters(cx);
    }

    pub(crate) fn database_clear_filters(&mut self, cx: &mut Context<Self>) {
        for field in [
            &self.databases.game_filter_fields.player1,
            &self.databases.game_filter_fields.player2,
            &self.databases.game_filter_fields.elo1_min,
            &self.databases.game_filter_fields.elo1_max,
            &self.databases.game_filter_fields.elo2_min,
            &self.databases.game_filter_fields.elo2_max,
            &self.databases.game_filter_fields.event,
            &self.databases.game_filter_fields.from,
            &self.databases.game_filter_fields.to,
            &self.databases.game_filter_fields.position,
        ] {
            field.update(cx, |field, cx| field.set_text(String::new(), cx));
        }
        self.databases.filter_sides = Sides::WhiteBlack;
        self.databases.filter_outcome = None;
        self.databases.filter_position = None;
        self.databases.position_editor.open = false;
        self.databases.position_editor.selected_piece = None;
        self.databases.scoutfish = None;
        if let Some(view) = &mut self.databases.view {
            view.filter_sides = Sides::WhiteBlack;
            view.filter_outcome = None;
        }
        self.database_apply_filters(cx);
    }

    pub(crate) fn database_toggle_filters(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.databases.view.as_mut() else {
            return;
        };
        view.filters_open = !view.filters_open;
        let open = view.filters_open;
        let key = view.path.to_string_lossy().into_owned();
        self.databases.state.filters_open.insert(key, open);
        self.persist_database_state();
        cx.notify();
    }

    pub(crate) fn database_toggle_position_editor(&mut self, cx: &mut Context<Self>) {
        self.databases.position_editor.open = !self.databases.position_editor.open;
        self.databases.position_editor.selected_piece = None;
        cx.notify();
    }

    pub(crate) fn database_position_select_piece(
        &mut self,
        piece: Option<char>,
        cx: &mut Context<Self>,
    ) {
        self.databases.position_editor.selected_piece = piece;
        cx.notify();
    }

    pub(crate) fn database_position_set_fen(&mut self, fen: String, cx: &mut Context<Self>) {
        let field = self.databases.game_filter_fields.position.clone();
        field.update(cx, |field, cx| field.set_text(fen, cx));
        cx.notify();
    }

    pub(crate) fn database_position_square(&mut self, square: usize, cx: &mut Context<Self>) {
        let current = self.databases.game_filter_fields.position.read(cx).text();
        let piece = self.databases.position_editor.selected_piece;
        let fen = fen_editor::set_square(&current, square, piece);
        self.database_position_set_fen(fen, cx);
    }

    pub(crate) fn database_open_scoutfish_modal(&mut self, cx: &mut Context<Self>) {
        self.databases.scoutfish = Some(ScoutfishModalState::new());
        cx.notify();
    }

    pub(crate) fn database_close_scoutfish_modal(&mut self, cx: &mut Context<Self>) {
        self.databases.scoutfish = None;
        cx.notify();
    }

    fn scoutfish_rule_field(
        &self,
        cx: &mut Context<Self>,
        key: String,
        placeholder: &'static str,
        value: String,
    ) -> Entity<TextField> {
        if let Some(modal) = &self.databases.scoutfish
            && let Some(field) = modal.fields.borrow().get(&key).cloned()
        {
            return field;
        }
        let weak = cx.weak_entity();
        let key_for_change = key.clone();
        let key_for_debug = key.clone();
        let field = cx.new(|cx| {
            let mut field = TextField::new(cx, t(placeholder))
                .with_identity(format!("scoutfish-field-{key_for_debug}"), t(placeholder))
                .without_icon()
                .with_font_size(theme::scaled_font(theme::FONT_SM));
            field.set_text(value.clone(), cx);
            field.with_on_change(move |text, cx| {
                let key = key_for_change.clone();
                let _ = weak.update(cx, |view, cx| {
                    view.scoutfish_field_changed(&key, text, cx);
                });
            })
        });
        if let Some(modal) = &self.databases.scoutfish {
            modal.fields.borrow_mut().insert(key, field.clone());
        }
        field
    }

    fn parse_scoutfish_key(key: &str) -> Option<(String, usize)> {
        let (condition_id, rule_index) = key.rsplit_once(':')?;
        Some((condition_id.to_string(), rule_index.parse().ok()?))
    }

    fn scoutfish_field_changed(&mut self, key: &str, text: String, cx: &mut Context<Self>) {
        let Some((condition_id, rule_index)) = Self::parse_scoutfish_key(key) else {
            return;
        };
        let values: Vec<String> = text
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .collect();
        if let Some(modal) = &mut self.databases.scoutfish
            && let Some(condition) = modal
                .state
                .conditions
                .iter_mut()
                .find(|condition| condition.id == condition_id)
            && let Some(rule) = condition.rules.get_mut(rule_index)
        {
            rule.values = values;
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_set_mode(&mut self, mode: ScoutfishMode, cx: &mut Context<Self>) {
        if let Some(modal) = &mut self.databases.scoutfish {
            let next = change_query_mode(&modal.state, mode);
            modal.state = next;
            modal.rule_type_open = None;
            modal.clear_fields();
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_toggle_json(&mut self, cx: &mut Context<Self>) {
        if let Some(modal) = &mut self.databases.scoutfish {
            modal.show_json = !modal.show_json;
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_clear_all(&mut self, cx: &mut Context<Self>) {
        if let Some(modal) = &mut self.databases.scoutfish {
            modal.state = get_default_query_state();
            modal.rule_type_open = None;
            modal.open_boards.clear();
            modal.collapsed.clear();
            modal.selected_piece = None;
            modal.clear_fields();
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_add_condition(&mut self, cx: &mut Context<Self>) {
        if let Some(modal) = &mut self.databases.scoutfish {
            modal.state.conditions.push(create_empty_condition());
            modal.clear_fields();
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_remove_condition(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(modal) = &mut self.databases.scoutfish
            && modal.state.conditions.len() > 1
            && index < modal.state.conditions.len()
        {
            modal.state.conditions.remove(index);
            modal.rule_type_open = None;
            modal.clear_fields();
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_move_condition(
        &mut self,
        index: usize,
        delta: i32,
        cx: &mut Context<Self>,
    ) {
        if let Some(modal) = &mut self.databases.scoutfish {
            let len = modal.state.conditions.len();
            let target = index as i32 + delta;
            if target >= 0 && (target as usize) < len && index < len {
                modal.state.conditions.swap(index, target as usize);
                modal.clear_fields();
            }
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_toggle_collapse(&mut self, condition_id: &str, cx: &mut Context<Self>) {
        if let Some(modal) = &mut self.databases.scoutfish {
            if modal.collapsed.contains(condition_id) {
                modal.collapsed.remove(condition_id);
            } else {
                modal.collapsed.insert(condition_id.to_string());
            }
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_toggle_rule_type_menu(
        &mut self,
        condition_id: &str,
        rule_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(modal) = &mut self.databases.scoutfish {
            let key = (condition_id.to_string(), rule_index);
            modal.rule_type_open = if modal.rule_type_open.as_ref() == Some(&key) {
                None
            } else {
                Some(key)
            };
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_set_rule_type(
        &mut self,
        condition_index: usize,
        rule_index: usize,
        rule_type: ConditionRuleType,
        cx: &mut Context<Self>,
    ) {
        if let Some(modal) = &mut self.databases.scoutfish {
            if let Some(rule) = modal
                .state
                .conditions
                .get_mut(condition_index)
                .and_then(|condition| condition.rules.get_mut(rule_index))
            {
                rule.rule_type = rule_type;
                rule.values.clear();
            }
            modal.rule_type_open = None;
            modal.clear_fields();
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_add_rule(&mut self, condition_index: usize, cx: &mut Context<Self>) {
        if let Some(modal) = &mut self.databases.scoutfish {
            if let Some(condition) = modal.state.conditions.get_mut(condition_index)
                && let Some(rule_type) = get_available_rule_types(&condition.rules).first().copied()
            {
                condition.rules.push(create_empty_rule(rule_type));
            }
            modal.clear_fields();
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_remove_rule(
        &mut self,
        condition_index: usize,
        rule_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(modal) = &mut self.databases.scoutfish {
            if let Some(condition) = modal.state.conditions.get_mut(condition_index)
                && condition.rules.len() > 1
                && rule_index < condition.rules.len()
            {
                condition.rules.remove(rule_index);
            }
            modal.rule_type_open = None;
            modal.clear_fields();
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_set_values(
        &mut self,
        condition_index: usize,
        rule_index: usize,
        values: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(modal) = &mut self.databases.scoutfish
            && let Some(rule) = modal
                .state
                .conditions
                .get_mut(condition_index)
                .and_then(|condition| condition.rules.get_mut(rule_index))
        {
            rule.values = values;
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_adjust_piece_count(
        &mut self,
        condition_index: usize,
        rule_index: usize,
        white: bool,
        role: char,
        delta: i32,
        cx: &mut Context<Self>,
    ) {
        let Some(modal) = &mut self.databases.scoutfish else {
            return;
        };
        let Some(rule) = modal
            .state
            .conditions
            .get_mut(condition_index)
            .and_then(|condition| condition.rules.get_mut(rule_index))
        else {
            return;
        };
        let kind = rule.rule_type;
        let value = rule.values.first().cloned().unwrap_or_default();
        let (mut white_counts, mut black_counts) = if kind == ConditionRuleType::Material {
            parse_material(&value)
        } else {
            parse_imbalance(&value)
        };
        let Some(piece_index) = PIECES.iter().position(|piece| piece.role == role) else {
            return;
        };
        let counts = if white {
            &mut white_counts
        } else {
            &mut black_counts
        };
        let next = (counts[piece_index] as i32 + delta).clamp(0, 9) as u8;
        counts[piece_index] = next;
        let next_value = if kind == ConditionRuleType::Material {
            build_material(&white_counts, &black_counts)
        } else {
            build_imbalance(&white_counts, &black_counts)
        };
        rule.values = if next_value.is_empty() {
            Vec::new()
        } else {
            vec![next_value]
        };
        cx.notify();
    }

    pub(crate) fn scoutfish_toggle_moved_piece(
        &mut self,
        condition_index: usize,
        rule_index: usize,
        role: char,
        cx: &mut Context<Self>,
    ) {
        if let Some(modal) = &mut self.databases.scoutfish
            && let Some(rule) = modal
                .state
                .conditions
                .get_mut(condition_index)
                .and_then(|condition| condition.rules.get_mut(rule_index))
        {
            let current = rule.values.first().cloned().unwrap_or_default();
            let mut counts = parse_piece_counts(&current);
            if let Some(index) = PIECES.iter().position(|piece| piece.role == role) {
                counts[index] = if counts[index] > 0 { 0 } else { 1 };
            }
            rule.values = vec![serialize_piece_counts(&counts)];
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_toggle_board(
        &mut self,
        condition_id: &str,
        rule_index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(modal) = &mut self.databases.scoutfish {
            let key = (condition_id.to_string(), rule_index);
            if modal.open_boards.contains(&key) {
                modal.open_boards.remove(&key);
            } else {
                modal.open_boards.insert(key);
                modal.selected_piece = None;
            }
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_select_piece(&mut self, piece: Option<char>, cx: &mut Context<Self>) {
        if let Some(modal) = &mut self.databases.scoutfish {
            modal.selected_piece = piece;
        }
        cx.notify();
    }

    pub(crate) fn scoutfish_board_square(
        &mut self,
        condition_index: usize,
        rule_index: usize,
        square: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(modal) = &mut self.databases.scoutfish else {
            return;
        };
        let selected = modal.selected_piece;
        let Some(rule) = modal
            .state
            .conditions
            .get_mut(condition_index)
            .and_then(|condition| condition.rules.get_mut(rule_index))
        else {
            return;
        };
        let current = rule.values.first().cloned().unwrap_or_default();
        let fen = fen_editor::set_square(&current, square, selected);
        if rule.values.is_empty() {
            rule.values.push(fen);
        } else {
            rule.values[0] = fen;
        }
        modal.clear_fields();
        cx.notify();
    }

    pub(crate) fn scoutfish_apply(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = &self.databases.scoutfish else {
            return;
        };
        let Some(json) = build_scoutfish_json_string(&modal.state) else {
            return;
        };
        self.databases.filter_position = Some(PositionFilter::Scoutfish(json));
        let field = self.databases.game_filter_fields.position.clone();
        field.update(cx, |field, cx| field.set_text(String::new(), cx));
        self.databases.scoutfish = None;
        self.database_apply_filters(cx);
    }

    pub(crate) fn database_clear_position_filter(&mut self, cx: &mut Context<Self>) {
        self.databases.filter_position = None;
        let field = self.databases.game_filter_fields.position.clone();
        field.update(cx, |field, cx| field.set_text(String::new(), cx));
        self.database_apply_filters(cx);
    }

    fn reload_games(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.databases.view.as_ref() else {
            return;
        };
        let path = view.path.clone();
        let query = match self.database_game_query(cx) {
            Ok(query) => query,
            Err(error) => {
                if let Some(view) = &mut self.databases.view {
                    view.games_loading = false;
                    view.games_error = error;
                }
                cx.notify();
                return;
            }
        };
        if query.position.is_some() && self.databases.service.db.extension_path().is_none() {
            if let Some(view) = self.databases.view.as_mut() {
                view.games_loading = false;
                view.games_error = format!(
                    "{} {}",
                    t(
                        "Position search needs the AIX extension, which is not available on this platform."
                    ),
                    self.databases
                        .service
                        .extension_error
                        .clone()
                        .unwrap_or_default()
                );
            }
            cx.notify();
            return;
        }
        let previous_selected = self
            .databases
            .view
            .as_ref()
            .and_then(|view| view.selected_game_id);
        let generation = {
            let view = self.databases.view.as_mut().unwrap();
            view.games_generation += 1;
            view.games_loading = true;
            view.games_error.clear();
            view.games_generation
        };
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.get_games(path, query).await },
            move |view, result, _cx| {
                let Some(state) = view.databases.view.as_mut() else {
                    return;
                };
                if state.games_generation != generation {
                    return;
                }
                state.games_loading = false;
                match result {
                    Ok(response) => {
                        state.games = response.data;
                        state.games_count = response.count;
                        state.preview_tree = None;
                        state.selected_game = None;
                        state.selected_game_id = None;
                        if let Some(id) = previous_selected
                            && let Some(index) = state.games.iter().position(|game| game.id == id)
                        {
                            state.selected_game = Some(index);
                            state.selected_game_id = Some(id);
                            state.preview_tree = tree_from_game(&state.games[index]).ok();
                        }
                    }
                    Err(error) => {
                        state.games_error =
                            format!("{}: {}", t("Database error"), db_error_text(&error));
                    }
                }
            },
        );
    }

    pub(crate) fn database_games_page(&mut self, page: i32, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view {
            if page < 1 {
                return;
            }
            view.games_page = page;
            view.selected_game = None;
            view.selected_game_id = None;
            view.preview_tree = None;
        }
        self.reload_games(cx);
        cx.notify();
    }

    pub(crate) fn database_games_page_size(&mut self, size: i32, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view {
            view.games_page_size = size.max(1);
            view.games_page = 1;
            view.selected_game = None;
            view.selected_game_id = None;
            view.preview_tree = None;
        }
        self.reload_games(cx);
        cx.notify();
    }

    pub(crate) fn database_sort_games(&mut self, sort: GameSort, cx: &mut Context<Self>) {
        let Some(view) = &mut self.databases.view else {
            return;
        };
        if view.games_sort == sort {
            view.games_direction = match view.games_direction {
                SortDirection::Asc => SortDirection::Desc,
                SortDirection::Desc => SortDirection::Asc,
            };
        } else {
            view.games_sort = sort;
            view.games_direction = SortDirection::Desc;
        }
        view.games_page = 1;
        self.reload_games(cx);
        cx.notify();
    }

    pub(crate) fn database_select_game(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(view) = &mut self.databases.view else {
            return;
        };
        let Some(game) = view.games.get(index).cloned() else {
            return;
        };
        view.selected_game = Some(index);
        view.selected_game_id = Some(game.id);
        view.preview_tree = tree_from_game(&game).ok();
        if let Some(tree) = &mut view.preview_tree {
            select_mainline_end(tree);
        }
        cx.notify();
    }

    pub(crate) fn database_open_game_index(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((path, managed, title, game)) = self.databases.view.as_ref().and_then(|view| {
            view.games
                .get(index)
                .cloned()
                .map(|game| (view.path.clone(), view.managed, view.title.clone(), game))
        }) else {
            return;
        };
        self.open_database_game(&path, &game, managed, &title, cx);
    }

    pub(crate) fn database_open_selected_game(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self
            .databases
            .view
            .as_ref()
            .and_then(|view| view.selected_game)
        {
            self.database_open_game_index(index, cx);
        }
    }

    pub(crate) fn open_database_game(
        &mut self,
        path: &Path,
        game: &NormalizedGame,
        managed: bool,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        let tree = match tree_from_game(game) {
            Ok(tree) => tree,
            Err(error) => {
                self.databases.error = format!("{}: {error}", t("Could not load game"));
                cx.notify();
                return;
            }
        };
        let white = if game.white.trim().is_empty() {
            "?"
        } else {
            game.white.trim()
        };
        let black = if game.black.trim().is_empty() {
            "?"
        } else {
            game.black.trim()
        };
        let mut doc = Document::new(tree, None, 0, None);
        doc.database = Some(DatabaseOrigin {
            path: path.to_path_buf(),
            game_id: game.id,
            managed,
            title: format!("{white} - {black}"),
        });
        if doc.database.as_ref().is_some_and(|origin| !origin.managed) {
            let _ = title;
        }
        self.add_tab(doc, cx);
    }

    #[allow(dead_code)]
    pub(crate) fn save_document_to_database(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.documents.get(self.game).cloned() else {
            return;
        };
        let origin = target.read(cx).database.clone();
        let Some(origin) = origin else {
            return;
        };
        if !origin.managed {
            self.message =
                t("This database was opened read-only. Use Save As to export a copy.").to_string();
            cx.notify();
            return;
        }
        if target.read(cx).saving || !self.remember_note(cx) {
            return;
        }
        let tree = target.read(cx).tree.clone();
        let revision = target.update(cx, |doc, _| {
            doc.saving = true;
            doc.revision
        });
        let pgn = tree.to_pgn();
        self.message = t("Saving to database…").to_string();
        cx.notify();
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let path = origin.path.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.write_db_game(path, origin.game_id, pgn).await },
            move |view, result, cx| {
                target.update(cx, |doc, _| {
                    doc.saving = false;
                    if result.is_ok() {
                        doc.saved = revision;
                        doc.auto_save_paused = None;
                    } else {
                        let message = match &result {
                            Ok(()) => String::new(),
                            Err(error) => {
                                format!("{}: {}", t("Database error"), db_error_text(error))
                            }
                        };
                        doc.auto_save_paused = Some(crate::document::AutoSaveFailure::Other {
                            path: Some(origin.path.clone()),
                            message,
                        });
                    }
                });
                match result {
                    Ok(()) => {
                        view.message = t("Saved to database").to_string();
                        if view
                            .databases
                            .view
                            .as_ref()
                            .is_some_and(|state| state.path == origin.path)
                        {
                            view.reload_current_view(cx);
                        }
                    }
                    Err(error) => {
                        view.message = format!("{}: {}", t("Database error"), db_error_text(&error))
                    }
                }
            },
        );
    }

    /// Saves a database-origin document through the same `write_db_game`
    /// path as the "Save to database" button, invoking the optional callback
    /// so Ctrl/Cmd+S and close-dirty Save can share it.
    pub(crate) fn save_document_to_database_at(
        &mut self,
        index: usize,
        window: &mut gpui::Window,
        on_done: Option<crate::tabs::SaveCallback>,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.documents.get(index).cloned() else {
            if let Some(callback) = on_done {
                callback(self, window, false, cx);
            }
            return;
        };
        let Some(origin) = target.read(cx).database.clone() else {
            if let Some(callback) = on_done {
                callback(self, window, false, cx);
            }
            return;
        };
        if !origin.managed {
            target.update(cx, |doc, _| {
                doc.auto_save_paused = Some(crate::document::AutoSaveFailure::ReadOnly(
                    origin.path.clone(),
                ));
            });
            self.message =
                t("This database was opened read-only. Use Save As to export a copy.").to_string();
            if let Some(callback) = on_done {
                callback(self, window, false, cx);
            }
            cx.notify();
            return;
        }
        if target.read(cx).saving || (index == self.game && !self.remember_note(cx)) {
            if let Some(callback) = on_done {
                callback(self, window, false, cx);
            }
            return;
        }
        let tree = target.read(cx).tree.clone();
        let revision = target.update(cx, |doc, _| {
            doc.saving = true;
            doc.revision
        });
        let pgn = tree.to_pgn();
        self.message = t("Saving to database…").to_string();
        cx.notify();
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let path = origin.path.clone();
        spawn_db_future_in(
            cx,
            window,
            &service,
            async move { db.write_db_game(path, origin.game_id, pgn).await },
            move |view, window, result, cx| {
                target.update(cx, |doc, _| {
                    doc.saving = false;
                    match &result {
                        Ok(()) => {
                            doc.saved = revision;
                            doc.auto_save_paused = None;
                        }
                        Err(error) => {
                            let message =
                                format!("{}: {}", t("Database error"), db_error_text(error));
                            doc.auto_save_paused = Some(crate::document::AutoSaveFailure::Other {
                                path: Some(origin.path.clone()),
                                message,
                            });
                        }
                    }
                });
                match result {
                    Ok(()) => {
                        view.message = t("Saved to database").to_string();
                        if view
                            .databases
                            .view
                            .as_ref()
                            .is_some_and(|state| state.path == origin.path)
                        {
                            view.reload_current_view(cx);
                        }
                        view.mark_session_dirty(cx);
                        view.schedule_auto_save(cx);
                        if let Some(callback) = on_done {
                            callback(view, window, true, cx);
                        }
                    }
                    Err(error) => {
                        view.message =
                            format!("{}: {}", t("Database error"), db_error_text(&error));
                        if let Some(callback) = on_done {
                            callback(view, window, false, cx);
                        }
                    }
                }
            },
        );
    }

    pub(crate) fn database_toggle_game_selected(&mut self, id: i32, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view {
            if !view.games_selection.ids.remove(&id) {
                view.games_selection.ids.insert(id);
            }
            cx.notify();
        }
    }

    pub(crate) fn database_clear_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view {
            view.games_selection.ids.clear();
            cx.notify();
        }
    }

    pub(crate) fn database_select_all_matching(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.databases.view.as_ref() else {
            return;
        };
        let path = view.path.clone();
        let query = match self.database_collection_query(cx) {
            Ok(query) => query,
            Err(error) => {
                self.databases.error = error;
                cx.notify();
                return;
            }
        };
        let generation = view.games_generation;
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.collection_ids(path, query).await },
            move |view, result, cx| {
                let Some(state) = view.databases.view.as_mut() else {
                    return;
                };
                if state.games_generation != generation {
                    return;
                }
                match result {
                    Ok(ids) => {
                        state.games_selection.ids = ids.into_iter().collect();
                        view.databases.error.clear();
                    }
                    Err(error) => {
                        view.databases.error =
                            format!("{}: {}", t("Database error"), db_error_text(&error));
                    }
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    fn selected_game_ids(&self) -> Vec<i32> {
        let Some(view) = self.databases.view.as_ref() else {
            return Vec::new();
        };
        let mut ids: Vec<i32> = view.games_selection.ids.iter().copied().collect();
        ids.sort_unstable();
        ids
    }

    pub(crate) fn database_export_selection_picker(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.databases.view.as_ref() else {
            return;
        };
        let ids = self.selected_game_ids();
        if ids.is_empty() {
            return;
        }
        let file = view.path.clone();
        let folder = self
            .databases
            .profile_dir
            .clone()
            .or_else(std::env::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let prompt = cx.prompt_for_new_path(&folder, Some("collection.pgn"));
        cx.spawn(async move |this, cx| {
            let result = prompt.await;
            this.update(cx, |view, cx| match result {
                Ok(Ok(Some(dest))) => {
                    view.export_collection_to_pgn(file.clone(), ids.clone(), dest, cx);
                }
                Ok(Err(error)) => {
                    view.databases.error = format!("{}: {error}", t("Export failed"));
                    cx.notify();
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn export_collection_to_pgn(
        &mut self,
        file: PathBuf,
        ids: Vec<i32>,
        dest: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let dest = ensure_pgn_path(dest);
        if dest.exists() {
            self.databases.error =
                t("Choose a new output file; existing files are not overwritten.").to_string();
            cx.notify();
            return;
        }
        if ids.is_empty() {
            return;
        }
        let count = ids.len();
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let dest_task = dest.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.export_collection(file, ids, dest_task).await },
            move |view, result, _cx| match result {
                Ok(()) => {
                    view.databases.error.clear();
                    view.databases.message = format!(
                        "{} {count} {} {}",
                        t("Exported games:"),
                        t("to"),
                        dest.display()
                    );
                }
                Err(error) => {
                    view.databases.error = format!("{}: {error}", t("Export failed"));
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn database_copy_selection_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.databases.view.as_ref() else {
            return;
        };
        let ids = self.selected_game_ids();
        if ids.is_empty() {
            return;
        }
        let file = view.path.clone();
        let title = view.title.clone();
        self.databases.collection_dialog = Some(CollectionDialog {
            kind: CollectionDialogKind::Copy,
            file,
            ids,
            title,
            create_new: false,
            destination: None,
            error: String::new(),
        });
        cx.notify();
    }

    pub(crate) fn database_delete_selection_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.databases.view.as_ref() else {
            return;
        };
        let managed = view.managed;
        let ids = self.selected_game_ids();
        if ids.is_empty() {
            return;
        }
        let file = view.path.clone();
        let title = view.title.clone();
        if !managed && self.readonly_error() {
            cx.notify();
            return;
        }
        self.databases.collection_dialog = Some(CollectionDialog {
            kind: CollectionDialogKind::Delete,
            file,
            ids,
            title,
            create_new: false,
            destination: None,
            error: String::new(),
        });
        cx.notify();
    }

    pub(crate) fn database_collection_dialog_cancel(&mut self, cx: &mut Context<Self>) {
        self.databases.collection_dialog = None;
        cx.notify();
    }

    pub(crate) fn database_copy_dialog_mode(&mut self, create_new: bool, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.databases.collection_dialog {
            dialog.create_new = create_new;
            dialog.destination = None;
            dialog.error.clear();
            cx.notify();
        }
    }

    pub(crate) fn database_copy_dialog_destination(
        &mut self,
        destination: PathBuf,
        cx: &mut Context<Self>,
    ) {
        if let Some(dialog) = &mut self.databases.collection_dialog {
            dialog.destination = Some(destination);
            dialog.create_new = false;
            dialog.error.clear();
            cx.notify();
        }
    }

    pub(crate) fn database_copy_dialog_pick_new(&mut self, cx: &mut Context<Self>) {
        let folder = self
            .database_dir()
            .or_else(|| self.databases.profile_dir.clone())
            .or_else(std::env::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let prompt = cx.prompt_for_new_path(&folder, Some("collection.duckdb"));
        cx.spawn(async move |this, cx| {
            let result = prompt.await;
            this.update(cx, |view, cx| match result {
                Ok(Ok(Some(path))) => {
                    if let Some(dialog) = &mut view.databases.collection_dialog {
                        dialog.create_new = true;
                        dialog.destination = Some(path);
                        dialog.error.clear();
                        cx.notify();
                    }
                }
                Ok(Err(error)) => {
                    if let Some(dialog) = &mut view.databases.collection_dialog {
                        dialog.error = error.to_string();
                        cx.notify();
                    }
                }
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn database_confirm_collection_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.databases.collection_dialog.take() else {
            return;
        };
        match dialog.kind {
            CollectionDialogKind::Delete => {
                let file = dialog.file.clone();
                let title = dialog.title.clone();
                let ids = dialog.ids.clone();
                let service = Arc::clone(&self.databases.service);
                let db = service.db.clone();
                spawn_db_future(
                    cx,
                    &service,
                    async move { db.delete_collection(file, ids).await },
                    move |view, result, cx| match result {
                        Ok(changed) => {
                            view.databases.error.clear();
                            view.databases.message = format!("{} {changed}", t("Deleted games:"));
                            if let Some(state) = &mut view.databases.view {
                                state.games_selection.ids.clear();
                                state.selected_game = None;
                                state.selected_game_id = None;
                                state.preview_tree = None;
                            }
                            view.refresh_database_list(cx);
                            view.reload_current_view(cx);
                        }
                        Err(error) => {
                            view.databases.error = format!("{}: {error}", t("Database error"));
                        }
                    },
                );
                let _ = title;
            }
            CollectionDialogKind::Copy => {
                let Some(destination) = dialog.destination.clone() else {
                    self.databases.collection_dialog = Some(dialog);
                    return;
                };
                if !self.is_managed_path(&destination) {
                    self.readonly_error();
                    self.databases.collection_dialog = Some(dialog);
                    cx.notify();
                    return;
                }
                if dialog.create_new && destination.exists() {
                    let mut dialog = dialog;
                    dialog.error =
                        t("The new database already exists. Choose another name.").to_string();
                    self.databases.collection_dialog = Some(dialog);
                    cx.notify();
                    return;
                }
                let file = dialog.file.clone();
                let ids = dialog.ids.clone();
                let create = dialog.create_new;
                let dest_for_message = destination.clone();
                let service = Arc::clone(&self.databases.service);
                let db = service.db.clone();
                spawn_db_future(
                    cx,
                    &service,
                    async move { db.copy_collection(file, ids, destination, create).await },
                    move |view, result, cx| match result {
                        Ok(count) => {
                            view.databases.error.clear();
                            view.databases.message = format!(
                                "{} {count} {} {}",
                                t("Copied games:"),
                                t("to"),
                                dest_for_message.display()
                            );
                            view.refresh_database_list(cx);
                        }
                        Err(error) => {
                            view.databases.error = format!("{}: {error}", t("Database error"));
                        }
                    },
                );
            }
        }
        cx.notify();
    }

    pub(crate) fn database_request_delete_game(
        &mut self,
        file: PathBuf,
        id: i32,
        title: String,
        cx: &mut Context<Self>,
    ) {
        if !self.is_managed_path(&file) && self.readonly_error() {
            cx.notify();
            return;
        }
        self.databases.delete_game_confirm = Some((file, id, title));
        cx.notify();
    }

    pub(crate) fn database_cancel_delete_game(&mut self, cx: &mut Context<Self>) {
        self.databases.delete_game_confirm = None;
        cx.notify();
    }

    pub(crate) fn database_confirm_delete_game(&mut self, cx: &mut Context<Self>) {
        let Some((file, id, _title)) = self.databases.delete_game_confirm.take() else {
            return;
        };
        if !self.is_managed_path(&file) && self.readonly_error() {
            cx.notify();
            return;
        }
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.delete_db_game(file, id).await },
            |view, result, cx| match result {
                Ok(()) => {
                    view.databases.error.clear();
                    view.databases.message = t("Game deleted").to_string();
                    view.refresh_database_list(cx);
                    view.reload_current_view(cx);
                }
                Err(error) => {
                    view.databases.error = format!("{}: {error}", t("Database error"));
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn database_preview_move(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view
            && let Some(tree) = &mut view.preview_tree
        {
            if id < tree.nodes().len() {
                tree.select(id);
            }
            cx.notify();
        }
    }

    pub(crate) fn database_preview_nav(&mut self, back: bool, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view
            && let Some(tree) = &mut view.preview_tree
        {
            if back {
                tree.back();
            } else {
                tree.forward();
            }
            cx.notify();
        }
    }

    fn database_player_query(&self, cx: &App) -> Result<PlayerQuery, String> {
        let Some(view) = self.databases.view.as_ref() else {
            return Err(t("No database selected").to_string());
        };
        let name = self
            .databases
            .players_search
            .read(cx)
            .text()
            .trim()
            .to_string();
        let range = parse_elo_range(
            &self.databases.player_filter_fields.min_elo.read(cx).text(),
            &self.databases.player_filter_fields.max_elo.read(cx).text(),
        )?;
        Ok(PlayerQuery {
            options: QueryOptions {
                skip_count: false,
                page: Some(view.players_page),
                page_size: Some(view.players_page_size),
                sort: view.players_sort.clone(),
                direction: view.players_direction.clone(),
            },
            name: (!name.is_empty()).then_some(name),
            range,
        })
    }

    pub(crate) fn reload_players(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.databases.view.as_ref() else {
            return;
        };
        let path = view.path.clone();
        let query = match self.database_player_query(cx) {
            Ok(query) => query,
            Err(error) => {
                if let Some(view) = &mut self.databases.view {
                    view.players_loading = false;
                    view.players_error = error;
                }
                cx.notify();
                return;
            }
        };
        let generation = {
            let view = self.databases.view.as_mut().unwrap();
            view.players_generation += 1;
            view.players_loading = true;
            view.players_error.clear();
            view.players_generation
        };
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.get_players(path, query).await },
            move |view, result, _cx| {
                let Some(state) = view.databases.view.as_mut() else {
                    return;
                };
                if state.players_generation != generation {
                    return;
                }
                state.players_loading = false;
                match result {
                    Ok(response) => {
                        state.players = response.data;
                        state.players_count = response.count;
                        if let Some(name) = state.selected_player_name.clone() {
                            if let Some(index) = state
                                .players
                                .iter()
                                .position(|player| player.name.as_deref() == Some(name.as_str()))
                            {
                                state.selected_player = Some(index);
                            } else {
                                state.selected_player = None;
                                state.selected_player_name = None;
                                state.player_info = None;
                                state.player_info_loading = false;
                            }
                        } else {
                            state.selected_player = None;
                        }
                    }
                    Err(error) => {
                        state.players_error =
                            format!("{}: {}", t("Database error"), db_error_text(&error));
                    }
                }
            },
        );
    }

    pub(crate) fn database_player_search_changed(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::DatabaseView {
            return;
        }
        let token = {
            let Some(view) = &mut self.databases.view else {
                return;
            };
            if view.tab != DbTab::Players {
                cx.notify();
                return;
            }
            view.players_page = 1;
            view.players_debounce += 1;
            view.players_debounce
        };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            executor.timer(Duration::from_millis(160)).await;
            this.update(cx, |view, cx| {
                let matches = view.databases.view.as_ref().is_some_and(|state| {
                    state.players_debounce == token && state.tab == DbTab::Players
                });
                if matches && view.page == Page::DatabaseView {
                    view.reload_players(cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn database_apply_player_filters(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view {
            view.players_page = 1;
        }
        self.reload_players(cx);
        cx.notify();
    }

    pub(crate) fn database_players_page(&mut self, page: i32, cx: &mut Context<Self>) {
        if page < 1 {
            return;
        }
        if let Some(view) = &mut self.databases.view {
            view.players_page = page;
            view.selected_player = None;
            view.selected_player_name = None;
            view.player_info = None;
            view.player_info_loading = false;
            view.player_info_error.clear();
        }
        self.reload_players(cx);
        cx.notify();
    }

    pub(crate) fn database_players_sort(&mut self, sort: PlayerSort, cx: &mut Context<Self>) {
        let Some(view) = &mut self.databases.view else {
            return;
        };
        if view.players_sort == sort {
            view.players_direction = match view.players_direction {
                SortDirection::Asc => SortDirection::Desc,
                SortDirection::Desc => SortDirection::Asc,
            };
        } else {
            view.players_sort = sort;
            view.players_direction = SortDirection::Asc;
        }
        view.players_page = 1;
        self.reload_players(cx);
        cx.notify();
    }

    pub(crate) fn database_select_player(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(name) = self.databases.view.as_mut().and_then(|view| {
            let player = view.players.get(index).cloned()?;
            view.selected_player = Some(index);
            view.selected_player_name = player.name.clone();
            Some(player.name)
        }) else {
            return;
        };
        if let Some(name) = name {
            self.start_player_info(name, cx);
        }
        cx.notify();
    }

    fn start_player_info(&mut self, name: String, cx: &mut Context<Self>) {
        self.player_card_start_fide_match(
            crate::player_card::PlayerCardSource::Database,
            name.clone(),
            cx,
        );
        let Some(view) = self.databases.view.as_ref() else {
            return;
        };
        let file = view.path.clone();
        let generation = {
            let view = self.databases.view.as_mut().unwrap();
            view.player_info_generation += 1;
            view.player_info_loading = true;
            view.player_info_error.clear();
            view.player_info = None;
            view.player_progress = Some(0.0);
            view.player_info_generation
        };
        let token = CancelToken::new();
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        let name_task = name.clone();
        let name_event = name.clone();
        spawn_progress_task(
            cx,
            &service,
            token,
            None,
            move |sink, _cancel| async move { db.get_players_game_info(file, name_task, sink).await },
            move |view, event| {
                if let Some(state) = &mut view.databases.view
                    && state.player_info_generation == generation
                    && state.selected_player_name.as_deref() == Some(name_event.as_str())
                    && let DbProgressEvent::Database(progress) = event
                {
                    state.player_progress = Some(progress.progress);
                }
            },
            move |view, result, _cx| {
                let Some(state) = &mut view.databases.view else {
                    return;
                };
                if state.player_info_generation != generation
                    || state.selected_player_name.as_deref() != Some(name.as_str())
                {
                    return;
                }
                state.player_info_loading = false;
                state.player_progress = None;
                match result {
                    Ok(info) => {
                        state.player_info_error.clear();
                        state.player_info = Some(info);
                    }
                    Err(error) => {
                        state.player_info_error = db_error_text(&error);
                    }
                }
            },
        );
        cx.notify();
    }

    fn database_tournament_query(&self, cx: &App) -> Result<TournamentQuery, String> {
        let Some(view) = self.databases.view.as_ref() else {
            return Err(t("No database selected").to_string());
        };
        let name = self
            .databases
            .tournaments_search
            .read(cx)
            .text()
            .trim()
            .to_string();
        Ok(TournamentQuery {
            options: QueryOptions {
                skip_count: false,
                page: Some(view.tournaments_page),
                page_size: Some(view.tournaments_page_size),
                sort: view.tournaments_sort.clone(),
                direction: view.tournaments_direction.clone(),
            },
            name: (!name.is_empty()).then_some(name),
        })
    }

    pub(crate) fn reload_tournaments(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.databases.view.as_ref() else {
            return;
        };
        let path = view.path.clone();
        let query = match self.database_tournament_query(cx) {
            Ok(query) => query,
            Err(error) => {
                if let Some(view) = &mut self.databases.view {
                    view.tournaments_loading = false;
                    view.tournaments_error = error;
                }
                cx.notify();
                return;
            }
        };
        let generation = {
            let view = self.databases.view.as_mut().unwrap();
            view.tournaments_generation += 1;
            view.tournaments_loading = true;
            view.tournaments_error.clear();
            view.tournaments_generation
        };
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.get_tournaments(path, query).await },
            move |view, result, _cx| {
                let Some(state) = view.databases.view.as_mut() else {
                    return;
                };
                if state.tournaments_generation != generation {
                    return;
                }
                state.tournaments_loading = false;
                match result {
                    Ok(response) => {
                        state.tournaments = response.data;
                        state.tournaments_count = response.count;
                        if let Some(name) = state.selected_tournament_name.clone() {
                            if let Some(index) = state
                                .tournaments
                                .iter()
                                .position(|event| event.name.as_deref() == Some(name.as_str()))
                            {
                                state.selected_tournament = Some(index);
                            } else {
                                state.selected_tournament = None;
                                state.selected_tournament_name = None;
                                state.tournament_games.clear();
                            }
                        } else {
                            state.selected_tournament = None;
                        }
                    }
                    Err(error) => {
                        state.tournaments_error =
                            format!("{}: {}", t("Database error"), db_error_text(&error));
                    }
                }
            },
        );
    }

    pub(crate) fn database_tournament_search_changed(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::DatabaseView {
            return;
        }
        let token = {
            let Some(view) = &mut self.databases.view else {
                return;
            };
            if view.tab != DbTab::Tournaments {
                cx.notify();
                return;
            }
            view.tournaments_page = 1;
            view.tournaments_debounce += 1;
            view.tournaments_debounce
        };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            executor.timer(Duration::from_millis(160)).await;
            this.update(cx, |view, cx| {
                let matches = view.databases.view.as_ref().is_some_and(|state| {
                    state.tournaments_debounce == token && state.tab == DbTab::Tournaments
                });
                if matches && view.page == Page::DatabaseView {
                    view.reload_tournaments(cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn database_tournaments_page(&mut self, page: i32, cx: &mut Context<Self>) {
        if page < 1 {
            return;
        }
        if let Some(view) = &mut self.databases.view {
            view.tournaments_page = page;
            view.selected_tournament = None;
            view.selected_tournament_name = None;
            view.tournament_games.clear();
        }
        self.reload_tournaments(cx);
        cx.notify();
    }

    pub(crate) fn database_tournaments_sort(
        &mut self,
        sort: TournamentSort,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &mut self.databases.view else {
            return;
        };
        if view.tournaments_sort == sort {
            view.tournaments_direction = match view.tournaments_direction {
                SortDirection::Asc => SortDirection::Desc,
                SortDirection::Desc => SortDirection::Asc,
            };
        } else {
            view.tournaments_sort = sort;
            view.tournaments_direction = SortDirection::Desc;
        }
        view.tournaments_page = 1;
        self.reload_tournaments(cx);
        cx.notify();
    }

    pub(crate) fn database_select_tournament(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(name) = self.databases.view.as_mut().and_then(|view| {
            let event = view.tournaments.get(index).cloned()?;
            view.selected_tournament = Some(index);
            view.selected_tournament_name = event.name.clone();
            view.tournament_tab = TournamentTab::Games;
            view.tournament_page = 1;
            Some(event.name)
        }) else {
            return;
        };
        if name.is_some() {
            self.reload_tournament_games(cx);
        }
        cx.notify();
    }

    fn reload_tournament_games(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.databases.view.as_ref() else {
            return;
        };
        let Some(name) = view.selected_tournament_name.clone() else {
            return;
        };
        let path = view.path.clone();
        let generation = {
            let view = self.databases.view.as_mut().unwrap();
            view.tournament_games_generation += 1;
            view.tournament_games_loading = true;
            view.tournament_games_error.clear();
            view.tournament_games_generation
        };
        let query = GameQuery {
            options: Some(QueryOptions {
                skip_count: true,
                page: None,
                page_size: None,
                sort: GameSort::Date,
                direction: SortDirection::Asc,
            }),
            tournament: Some(name),
            ..Default::default()
        };
        let service = Arc::clone(&self.databases.service);
        let db = service.db.clone();
        spawn_db_future(
            cx,
            &service,
            async move { db.get_games(path, query).await },
            move |view, result, _cx| {
                let Some(state) = view.databases.view.as_mut() else {
                    return;
                };
                if state.tournament_games_generation != generation {
                    return;
                }
                state.tournament_games_loading = false;
                match result {
                    Ok(response) => {
                        state.tournament_games = response.data;
                        sort_tournament_games(
                            &mut state.tournament_games,
                            state.tournament_sort,
                            &state.tournament_direction,
                        );
                    }
                    Err(error) => {
                        state.tournament_games_error = db_error_text(&error);
                    }
                }
            },
        );
    }

    fn database_tournament_tab(&mut self, tab: TournamentTab, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view {
            view.tournament_tab = tab;
            cx.notify();
        }
    }

    fn database_tournament_game_sort(
        &mut self,
        field: TournamentSortField,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = &mut self.databases.view {
            if view.tournament_sort == field {
                view.tournament_direction = match view.tournament_direction {
                    SortDirection::Asc => SortDirection::Desc,
                    SortDirection::Desc => SortDirection::Asc,
                };
            } else {
                view.tournament_sort = field;
                view.tournament_direction = SortDirection::Asc;
            }
            view.tournament_page = 1;
            let direction = view.tournament_direction.clone();
            let sort = view.tournament_sort;
            sort_tournament_games(&mut view.tournament_games, sort, &direction);
            cx.notify();
        }
    }

    pub(crate) fn database_tournament_page(&mut self, page: i32, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view {
            view.tournament_page = page.max(1);
            cx.notify();
        }
    }

    pub(crate) fn database_open_tournament_game(&mut self, id: i32, cx: &mut Context<Self>) {
        let Some((path, managed, title, game)) = self.databases.view.as_ref().and_then(|view| {
            view.tournament_games
                .iter()
                .find(|game| game.id == id)
                .cloned()
                .map(|game| (view.path.clone(), view.managed, view.title.clone(), game))
        }) else {
            return;
        };
        self.open_database_game(&path, &game, managed, &title, cx);
    }

    pub(crate) fn shutdown_databases(&mut self) {
        self.databases_cancel_panel();
        if let Some(job) = &self.databases.job {
            job.cancel.cancel();
        }
    }

    fn database_filtered_entries(&self, cx: &App) -> Vec<DatabaseEntry> {
        let query = self.databases.search.read(cx).text().trim().to_lowercase();
        self.databases
            .entries
            .iter()
            .filter(|entry| {
                if query.is_empty() {
                    return true;
                }
                let title = entry.title().to_lowercase();
                let description = entry.description().to_lowercase();
                let filename = entry.filename().to_lowercase();
                let path = entry.path.to_string_lossy().to_lowercase();
                title.contains(&query)
                    || description.contains(&query)
                    || filename.contains(&query)
                    || path.contains(&query)
            })
            .cloned()
            .collect()
    }

    pub(crate) fn databases_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.databases.delete_confirm.is_some() {
            self.database_cancel_delete(cx);
            return true;
        }
        if self.databases.delete_game_confirm.is_some() {
            self.database_cancel_delete_game(cx);
            return true;
        }
        if self.databases.collection_dialog.is_some() {
            self.databases.collection_dialog = None;
            cx.notify();
            return true;
        }
        if self.databases.add_open {
            if self.databases.job.is_none() {
                self.database_close_add_dialog(cx);
                return true;
            }
            return false;
        }
        if self.page == Page::DatabaseView {
            self.database_back_to_list(cx);
            return true;
        }
        false
    }
}

fn labeled_field(label: &'static str, field: Entity<TextField>, width: f32) -> Div {
    let scale = theme::font_size_pct() as f32 / 100.0;
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .w(px(width * scale))
        .flex_none()
        .child(
            div()
                .whitespace_nowrap()
                .truncate()
                .text_size(px(theme::scaled_font(theme::FONT_XS)))
                .text_color(theme::dimmed())
                .child(t(label)),
        )
        .child(field)
}

fn labeled_field_flex(label: &'static str, field: Entity<TextField>) -> Div {
    let scale = theme::font_size_pct() as f32 / 100.0;
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .flex_1()
        .min_w(px(120. * scale))
        .child(
            div()
                .whitespace_nowrap()
                .truncate()
                .text_size(px(theme::scaled_font(theme::FONT_XS)))
                .text_color(theme::dimmed())
                .child(t(label)),
        )
        .child(field)
}

fn divider_label(label: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().flex_1().h(px(1.)).bg(theme::border()))
        .child(
            div()
                .text_size(px(theme::scaled_font(theme::FONT_XS)))
                .text_color(theme::dimmed())
                .child(t(label)),
        )
        .child(div().flex_1().h(px(1.)).bg(theme::border()))
}

fn stat_tile(label: &'static str, value: String) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(1.))
        .flex_1()
        .min_w_0()
        .px(px(4.))
        .py(px(4.))
        .child(
            div()
                .text_size(px(theme::scaled_font(10.)))
                .font_weight(theme::WEIGHT_BOLD)
                .text_color(theme::dimmed())
                .child(t(label).to_uppercase()),
        )
        .child(
            div()
                .whitespace_nowrap()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .font_weight(theme::WEIGHT_SEMIBOLD)
                .text_color(theme::text_bright())
                .child(value),
        )
}

fn progress_bar(fraction: Option<f32>) -> Div {
    let width = fraction.unwrap_or(0.35).clamp(0.03, 1.);
    div()
        .w_full()
        .h(px(8.))
        .rounded_full()
        .bg(theme::surface_hover())
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(width))
                .rounded_full()
                .bg(theme::primary_5()),
        )
}

fn badge(text: String, color: gpui::Rgba) -> Div {
    div()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(color.opacity(0.5))
        .bg(color.opacity(0.12))
        .text_size(px(theme::scaled_font(10.)))
        .font_weight(theme::WEIGHT_MEDIUM)
        .text_color(color)
        .child(text)
}

fn alert_box(message: String, color: gpui::Rgba, icon_name: Option<&'static str>) -> Div {
    let mut row = div()
        .flex()
        .items_start()
        .gap(px(8.))
        .p(px(8.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(color.opacity(0.5))
        .bg(color.opacity(0.1))
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .text_color(color);
    if let Some(name) = icon_name {
        row = row.child(icon(name, 16., color));
    }
    row.child(div().flex_1().min_w_0().child(message))
}

fn ellipsis_text(text: impl Into<String>, size: f32, color: gpui::Rgba) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(px(theme::scaled_font(size)))
        .text_color(color)
        .child(text.into())
}

fn chip_button(id: &'static str, label: String, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_selected(active)
        .tab_index(0)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .h(px(30.))
        .px(px(9.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(if active {
            theme::primary()
        } else {
            theme::border()
        })
        .bg(if active {
            theme::primary_light()
        } else {
            theme::surface()
        })
        .cursor_pointer()
        .focus(|s| s.border_color(theme::focus_ring()))
        .hover(|s| s.bg(theme::surface_hover()))
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .text_color(if active {
            theme::primary_light_text()
        } else {
            theme::text()
        })
        .child(label)
}

fn scaled_layout(value: f32) -> f32 {
    value * theme::font_size_pct() as f32 / 100.0
}

fn mini_button(label: String, debug: String, active: bool, danger: bool) -> Stateful<Div> {
    let id = debug.clone();
    let selector = debug;
    div()
        .id(id)
        .debug_selector(move || selector.clone())
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_selected(active)
        .tab_index(0)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .h(px(26.))
        .px(px(7.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(if active {
            theme::primary()
        } else if danger {
            theme::danger().opacity(0.6)
        } else {
            theme::border()
        })
        .bg(if active {
            theme::primary_light()
        } else {
            theme::surface()
        })
        .cursor_pointer()
        .focus(|s| s.border_color(theme::focus_ring()))
        .hover(|s| s.bg(theme::surface_hover()))
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .text_color(if active {
            theme::primary_light_text()
        } else if danger {
            theme::danger()
        } else {
            theme::text_bright()
        })
        .child(label)
}

fn icon_mini_button(
    icon_name: &'static str,
    label: String,
    debug: String,
    active: bool,
    danger: bool,
    icon_only: bool,
) -> Stateful<Div> {
    let id = debug.clone();
    let selector = debug;
    let color = if active {
        theme::primary_light_text()
    } else if danger {
        theme::danger()
    } else {
        theme::text_bright()
    };
    let mut button = div()
        .id(id)
        .debug_selector(move || selector.clone())
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_selected(active)
        .tab_index(0)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .h(px(26.))
        .px(px(if icon_only { 0. } else { 7. }))
        .when(icon_only, |b| b.w(px(24.)))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(if active {
            theme::primary()
        } else if danger {
            theme::danger().opacity(0.6)
        } else {
            theme::border()
        })
        .bg(if active {
            theme::primary_light()
        } else {
            theme::surface()
        })
        .cursor_pointer()
        .focus(|s| s.border_color(theme::focus_ring()))
        .hover(|s| s.bg(theme::surface_hover()))
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .text_color(color)
        .symbol_fallback()
        .child(icon(icon_name, 14., color));
    if !icon_only {
        button = button.child(label);
    }
    button
}

impl Workspace {
    fn database_position_edit(&mut self, edit: FenEdit, cx: &mut Context<Self>) {
        match edit {
            FenEdit::Square(square) => self.database_position_square(square, cx),
            FenEdit::Select(piece) => self.database_position_select_piece(piece, cx),
            FenEdit::Start => self.database_position_set_fen(fen_editor::set_start(), cx),
            FenEdit::Empty => self.database_position_set_fen(fen_editor::clear_board(), cx),
        }
    }

    fn position_editor_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let fen = self.databases.game_filter_fields.position.read(cx).text();
        let selected = self.databases.position_editor.selected_piece;
        let widget = self.fen_editor_widget(
            &FenWidget {
                prefix: "db-position",
                fen: &fen,
                selected,
                on_edit: Self::database_position_edit,
            },
            cx,
        );
        div()
            .id("db-position-editor")
            .debug_selector(|| "db-position-editor".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(8.))
            .rounded(px(theme::RADIUS_SM))
            .border_1()
            .border_color(theme::border())
            .bg(theme::surface())
            .child(
                div()
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .font_weight(theme::WEIGHT_SEMIBOLD)
                    .text_color(theme::dimmed())
                    .child(t("Position")),
            )
            .child(widget)
    }

    #[allow(clippy::too_many_arguments)]
    fn scoutfish_rule_editor(
        &self,
        condition_index: usize,
        rule_index: usize,
        condition: &ScoutfishCondition,
        rule: &ConditionRule,
        duplicate: bool,
        available: &[ConditionRuleType],
        can_remove: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let modal = self.databases.scoutfish.as_ref().expect("scoutfish modal");
        let key = format!("{}:{}", condition.id, rule_index);
        let debug_type = format!("scoutfish-rule-type-{condition_index}-{rule_index}");
        let mut type_button =
            mini_button(rule.rule_type.label().to_string(), debug_type, false, false)
                .border_color(if duplicate {
                    theme::danger()
                } else {
                    theme::border()
                })
                .child(icon("chevron-down", 12., theme::dimmed()))
                .on_click(cx.listener({
                    let condition_id = condition.id.clone();
                    move |view, _, _, cx| {
                        view.scoutfish_toggle_rule_type_menu(&condition_id, rule_index, cx);
                    }
                }));
        if duplicate {
            type_button = type_button.text_color(theme::danger());
        }
        let mut row = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(6.))
            .border_b_1()
            .border_color(theme::border_subtle())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(type_button)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .flex_1()
                            .min_w_0()
                            .text_size(px(theme::scaled_font(theme::FONT_XS)))
                            .text_color(if duplicate {
                                theme::danger()
                            } else {
                                theme::dimmed()
                            })
                            .when(duplicate, |d| d.child(t("Duplicate rule type"))),
                    )
                    .when(can_remove, |d| {
                        d.child(
                            icon_button(
                                format!("scoutfish-remove-rule-{condition_index}-{rule_index}"),
                                "trash",
                                "Remove rule",
                                false,
                                24.,
                            )
                            .debug_selector({
                                let debug =
                                    format!("scoutfish-remove-rule-{condition_index}-{rule_index}");
                                move || debug.clone()
                            })
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.scoutfish_remove_rule(condition_index, rule_index, cx);
                                },
                            )),
                        )
                    }),
            );
        let menu_key = (condition.id.clone(), rule_index);
        if modal.rule_type_open.as_ref() == Some(&menu_key) {
            let mut menu = div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .p(px(4.))
                .rounded(px(theme::RADIUS_SM))
                .border_1()
                .border_color(theme::border())
                .bg(theme::surface_deep());
            for (type_index, rule_type) in ConditionRuleType::ALL.into_iter().enumerate() {
                let allowed = rule_type == rule.rule_type || available.contains(&rule_type);
                let active = rule_type == rule.rule_type;
                let debug = format!(
                    "scoutfish-type-option-{condition_index}-{rule_index}-{}",
                    rule_type.as_str()
                );
                let id =
                    format!("scoutfish-type-option-{condition_index}-{rule_index}-{type_index}");
                let option = div()
                    .id(id)
                    .debug_selector({
                        let debug = debug.clone();
                        move || debug.clone()
                    })
                    .role(Role::Button)
                    .aria_label(rule_type.label())
                    .aria_selected(active)
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(theme::RADIUS_XS))
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(if allowed {
                        theme::text_bright()
                    } else {
                        theme::placeholder()
                    })
                    .when(active, |d| d.bg(theme::primary_light()))
                    .when(allowed, |d| {
                        d.cursor_pointer().hover(|s| s.bg(theme::surface_hover()))
                    })
                    .child(rule_type.label());
                menu = menu.child(if allowed {
                    option
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.scoutfish_set_rule_type(
                                condition_index,
                                rule_index,
                                rule_type,
                                cx,
                            );
                        }))
                        .into_any_element()
                } else {
                    option.into_any_element()
                });
            }
            row = row.child(menu);
        }

        let value_editor: AnyElement = match rule.rule_type {
            ConditionRuleType::Pass => div()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .text_color(theme::dimmed())
                .italic()
                .child(t("Matches any position"))
                .into_any_element(),
            ConditionRuleType::SubFen => {
                let field = self.scoutfish_rule_field(
                    cx,
                    key.clone(),
                    "Type a sub-FEN pattern and press Enter",
                    rule.values.join(", "),
                );
                let board_open = modal
                    .open_boards
                    .contains(&(condition.id.clone(), rule_index));
                let mut wrapper = div().flex().flex_col().gap(px(4.)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_1().min_w_0().child(field))
                        .child(
                            mini_button(
                                if board_open {
                                    t("Hide board").to_string()
                                } else {
                                    t("Edit board").to_string()
                                },
                                format!("scoutfish-board-toggle-{condition_index}-{rule_index}"),
                                board_open,
                                false,
                            )
                            .on_click(cx.listener({
                                let condition_id = condition.id.clone();
                                move |view, _, _, cx| {
                                    view.scoutfish_toggle_board(&condition_id, rule_index, cx);
                                }
                            })),
                        ),
                );
                if board_open {
                    let fen = rule.values.first().cloned().unwrap_or_default();
                    // Replaces the edited pattern and keeps the alternatives after it.
                    let set_pattern =
                        move |view: &mut Workspace, fen: String, cx: &mut Context<Workspace>| {
                            let mut values = vec![fen];
                            if let Some(modal) = &view.databases.scoutfish
                                && let Some(condition) = modal.state.conditions.get(condition_index)
                                && let Some(rule) = condition.rules.get(rule_index)
                            {
                                values.extend(rule.values.iter().skip(1).cloned());
                            }
                            view.scoutfish_set_values(condition_index, rule_index, values, cx);
                        };
                    let on_edit =
                        move |view: &mut Workspace, edit, cx: &mut Context<Workspace>| match edit {
                            FenEdit::Square(square) => {
                                view.scoutfish_board_square(condition_index, rule_index, square, cx)
                            }
                            FenEdit::Select(piece) => view.scoutfish_select_piece(piece, cx),
                            FenEdit::Start => set_pattern(view, fen_editor::set_start(), cx),
                            FenEdit::Empty => set_pattern(view, fen_editor::clear_board(), cx),
                        };
                    let widget = self.fen_editor_widget(
                        &FenWidget {
                            prefix: "scoutfish-subfen",
                            fen: &fen,
                            selected: modal.selected_piece,
                            on_edit,
                        },
                        cx,
                    );
                    wrapper = wrapper.child(widget);
                }
                wrapper.into_any_element()
            }
            ConditionRuleType::Material | ConditionRuleType::Imbalance => {
                let value = rule.values.first().cloned().unwrap_or_default();
                let (white_counts, black_counts) = if rule.rule_type == ConditionRuleType::Material
                {
                    parse_material(&value)
                } else {
                    parse_imbalance(&value)
                };
                let mut editor = div().flex().flex_col().gap(px(4.));
                for (white, counts) in [(true, white_counts), (false, black_counts)] {
                    let side_label = if white { t("White") } else { t("Black") };
                    let mut side = div().flex().items_center().gap(px(6.)).child(
                        div()
                            .w(px(42.))
                            .text_size(px(theme::scaled_font(theme::FONT_XS)))
                            .font_weight(theme::WEIGHT_SEMIBOLD)
                            .text_color(theme::text())
                            .child(side_label),
                    );
                    for (piece_index, piece) in PIECES.iter().enumerate() {
                        if piece.role == 'K' {
                            continue;
                        }
                        let count = counts[piece_index];
                        let side_key = if white { "white" } else { "black" };
                        let minus_debug = format!(
                            "scoutfish-count-{condition_index}-{rule_index}-{side_key}-{}-minus",
                            piece.role
                        );
                        let plus_debug = format!(
                            "scoutfish-count-{condition_index}-{rule_index}-{side_key}-{}-plus",
                            piece.role
                        );
                        let role = piece.role;
                        side = side.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .w(px(theme::scaled_font(30.)))
                                        .text_size(px(theme::scaled_font(10.)))
                                        .text_color(theme::dimmed())
                                        .child(piece.label),
                                )
                                .child(
                                    icon_mini_button(
                                        "minus",
                                        t("Decrease").to_string(),
                                        minus_debug,
                                        false,
                                        false,
                                        true,
                                    )
                                    .h(px(22.))
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            view.scoutfish_adjust_piece_count(
                                                condition_index,
                                                rule_index,
                                                white,
                                                role,
                                                -1,
                                                cx,
                                            );
                                        },
                                    )),
                                )
                                .child(
                                    div()
                                        .w(px(theme::scaled_font(18.)))
                                        .text_size(px(theme::scaled_font(theme::FONT_XS)))
                                        .text_color(if count > 0 {
                                            theme::text_bright()
                                        } else {
                                            theme::dimmed()
                                        })
                                        .text_align(gpui::TextAlign::Center)
                                        .child(count.to_string()),
                                )
                                .child(
                                    icon_mini_button(
                                        "plus",
                                        t("Increase").to_string(),
                                        plus_debug,
                                        false,
                                        false,
                                        true,
                                    )
                                    .h(px(22.))
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            view.scoutfish_adjust_piece_count(
                                                condition_index,
                                                rule_index,
                                                white,
                                                role,
                                                1,
                                                cx,
                                            );
                                        },
                                    )),
                                )
                                .child(
                                    div()
                                        .text_size(px(theme::scaled_font(14.)))
                                        .text_color(theme::dimmed())
                                        .symbol_fallback()
                                        .child(piece.symbol),
                                ),
                        );
                    }
                    editor = editor.child(side);
                }
                editor
                    .child(
                        div().flex().justify_end().child(
                            mini_button(
                                t("Clear").to_string(),
                                format!("scoutfish-count-clear-{condition_index}-{rule_index}"),
                                false,
                                false,
                            )
                            .when(value.is_empty(), |d| d.opacity(0.4))
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.scoutfish_set_values(
                                        condition_index,
                                        rule_index,
                                        Vec::new(),
                                        cx,
                                    );
                                },
                            )),
                        ),
                    )
                    .into_any_element()
            }
            ConditionRuleType::Moved | ConditionRuleType::Captured => {
                let exclude_king = rule.rule_type == ConditionRuleType::Captured;
                let value = rule.values.first().cloned().unwrap_or_default();
                let counts = parse_piece_counts(&value);
                let mut toggles = div().flex().items_center().gap(px(4.)).flex_wrap();
                for (piece_index, piece) in PIECES.iter().enumerate() {
                    if exclude_king && piece.role == 'K' {
                        continue;
                    }
                    let selected = counts[piece_index] > 0;
                    let role = piece.role;
                    toggles = toggles.child(
                        mini_button(
                            format!("{} {}", piece.symbol, piece.label),
                            format!("scoutfish-toggle-{condition_index}-{rule_index}-{}", role),
                            selected,
                            false,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.scoutfish_toggle_moved_piece(
                                condition_index,
                                rule_index,
                                role,
                                cx,
                            );
                        })),
                    );
                }
                toggles = toggles.child(
                    mini_button(
                        t("Clear").to_string(),
                        format!("scoutfish-toggle-clear-{condition_index}-{rule_index}"),
                        false,
                        false,
                    )
                    .when(value.is_empty(), |d| d.opacity(0.4))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.scoutfish_set_values(
                            condition_index,
                            rule_index,
                            vec![String::new()],
                            cx,
                        );
                    })),
                );
                let mut column = div().flex().flex_col().gap(px(4.)).child(toggles);
                if exclude_king && value.is_empty() {
                    column = column.child(
                        div()
                            .text_size(px(theme::scaled_font(theme::FONT_XS)))
                            .text_color(theme::dimmed())
                            .child(t("Quiet move")),
                    );
                }
                column.into_any_element()
            }
            ConditionRuleType::WhiteMove | ConditionRuleType::BlackMove => {
                let placeholder = if rule.rule_type == ConditionRuleType::WhiteMove {
                    "e.g. e8=Q, O-O — press Enter to add"
                } else {
                    "e.g. O-O-O, Rac1 — press Enter to add"
                };
                let field =
                    self.scoutfish_rule_field(cx, key.clone(), placeholder, rule.values.join(", "));
                div().child(field).into_any_element()
            }
            ConditionRuleType::Stm => {
                let current = rule.values.first().cloned().unwrap_or_default();
                let mut row = div().flex().items_center().gap(px(6.));
                for (value, label) in STM_OPTIONS {
                    let active = current == value;
                    row = row.child(
                        mini_button(
                            t(label).to_string(),
                            format!("scoutfish-stm-{condition_index}-{rule_index}-{value}"),
                            active,
                            false,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.scoutfish_set_values(
                                condition_index,
                                rule_index,
                                vec![value.to_string()],
                                cx,
                            );
                        })),
                    );
                }
                row = row.child(
                    mini_button(
                        t("Clear").to_string(),
                        format!("scoutfish-stm-clear-{condition_index}-{rule_index}"),
                        false,
                        false,
                    )
                    .when(current.is_empty(), |d| d.opacity(0.4))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.scoutfish_set_values(condition_index, rule_index, Vec::new(), cx);
                    })),
                );
                row.into_any_element()
            }
        };
        row.child(value_editor)
    }

    fn scoutfish_condition_card(
        &self,
        condition_index: usize,
        condition: &ScoutfishCondition,
        step: Option<usize>,
        is_only: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let modal = self.databases.scoutfish.as_ref().expect("scoutfish modal");
        let is_step = step.is_some();
        let collapsed = is_step && modal.collapsed.contains(&condition.id);
        let available = get_available_rule_types(&condition.rules);
        let duplicates = get_duplicate_rule_types(&condition.rules);
        let summary = condition
            .rules
            .iter()
            .map(|rule| {
                let value = if rule.rule_type == ConditionRuleType::Captured
                    && rule.values.first().is_none_or(|v| v.is_empty())
                {
                    t("Quiet move").to_string()
                } else {
                    rule.values.join(" / ")
                };
                if value.is_empty() {
                    rule.rule_type.label().to_string()
                } else {
                    format!("{}: {value}", rule.rule_type.label())
                }
            })
            .collect::<Vec<_>>()
            .join(" · ");
        let mut header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .when_some(step, |d, step| {
                        d.child(
                            div()
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(theme::RADIUS_SM))
                                .bg(theme::primary_light())
                                .text_size(px(theme::scaled_font(theme::FONT_XS)))
                                .font_weight(theme::WEIGHT_BOLD)
                                .text_color(theme::primary_light_text())
                                .child(format!("{} {}", t("Step"), step + 1)),
                        )
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(theme::scaled_font(theme::FONT_XS)))
                            .text_color(theme::dimmed())
                            .child(if collapsed {
                                summary.clone()
                            } else {
                                let count = condition.rules.len();
                                format!(
                                    "{count} {}",
                                    if count == 1 { t("rule") } else { t("rules") }
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .when(!collapsed, |d| {
                        let add_disabled = available.is_empty();
                        d.child(
                            mini_button(
                                format!("+ {}", t("Add rule")),
                                format!("scoutfish-add-rule-{condition_index}"),
                                false,
                                false,
                            )
                            .when(add_disabled, |b| b.opacity(0.4))
                            .when(!add_disabled, |b| {
                                b.on_click(cx.listener(move |view, _, _, cx| {
                                    view.scoutfish_add_rule(condition_index, cx);
                                }))
                            }),
                        )
                    })
                    .when(is_step, |d| {
                        let condition_id = condition.id.clone();
                        let collapsed_icon = if collapsed {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        };
                        d.child(
                            icon_button(
                                format!("scoutfish-collapse-{condition_index}"),
                                collapsed_icon,
                                if collapsed { "Expand" } else { "Collapse" },
                                false,
                                24.,
                            )
                            .debug_selector({
                                let debug = format!("scoutfish-collapse-{condition_index}");
                                move || debug.clone()
                            })
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.scoutfish_toggle_collapse(&condition_id, cx);
                                },
                            )),
                        )
                    })
                    .when(!is_only, |d| {
                        d.child(
                            icon_button(
                                format!("scoutfish-remove-condition-{condition_index}"),
                                "trash",
                                "Remove condition",
                                false,
                                24.,
                            )
                            .debug_selector({
                                let debug = format!("scoutfish-remove-condition-{condition_index}");
                                move || debug.clone()
                            })
                            .on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.scoutfish_remove_condition(condition_index, cx);
                                },
                            )),
                        )
                    }),
            );
        if let Some(step) = step {
            header = header.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        icon_mini_button(
                            "arrow-up-right",
                            t("Move step up").to_string(),
                            format!("scoutfish-step-up-{condition_index}"),
                            false,
                            false,
                            true,
                        )
                        .when(step == 0, |b| b.opacity(0.4))
                        .when(step > 0, |b| {
                            b.on_click(cx.listener(move |view, _, _, cx| {
                                view.scoutfish_move_condition(condition_index, -1, cx);
                            }))
                        }),
                    )
                    .child(
                        icon_mini_button(
                            "arrow-down-right",
                            t("Move step down").to_string(),
                            format!("scoutfish-step-down-{condition_index}"),
                            false,
                            false,
                            true,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.scoutfish_move_condition(condition_index, 1, cx);
                        })),
                    ),
            );
        }
        let mut card_div = div()
            .id(format!("scoutfish-condition-{condition_index}"))
            .debug_selector({
                let debug = format!("scoutfish-condition-{condition_index}");
                move || debug.clone()
            })
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(8.))
            .rounded(px(theme::RADIUS_SM))
            .border_1()
            .border_color(if is_step {
                theme::primary_5()
            } else {
                theme::success()
            })
            .bg(theme::surface())
            .child(header);
        if !collapsed {
            for (rule_index, rule) in condition.rules.iter().enumerate() {
                card_div = card_div.child(self.scoutfish_rule_editor(
                    condition_index,
                    rule_index,
                    condition,
                    rule,
                    duplicates.contains(&rule.rule_type),
                    &available,
                    condition.rules.len() > 1,
                    cx,
                ));
            }
        }
        card_div
    }

    fn scoutfish_modal_overlay(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let modal = self.databases.scoutfish.as_ref()?;
        let json = build_scoutfish_json(&modal.state);
        let valid = json.is_some();
        let duplicates = has_duplicate_rules(&modal.state);
        let ordered = modal.state.mode != ScoutfishMode::Simple;
        let mut content = div()
            .id("scoutfish-content")
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(theme::SPACE_MD));

        let mut mode_row = div().flex().items_center().gap(px(10.)).flex_wrap().child(
            div()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .font_weight(theme::WEIGHT_MEDIUM)
                .text_color(theme::text())
                .child(t("Query Mode")),
        );
        let mut segments = Vec::new();
        for mode in [
            ScoutfishMode::Simple,
            ScoutfishMode::Sequence,
            ScoutfishMode::Streak,
        ] {
            segments.push(
                segment(
                    format!("scoutfish-mode-{}", mode.as_str()),
                    t(mode.label()),
                    modal.state.mode == mode,
                )
                .debug_selector({
                    let debug = format!("scoutfish-mode-{}", mode.as_str());
                    move || debug.clone()
                })
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.scoutfish_set_mode(mode, cx);
                })),
            );
        }
        mode_row = mode_row.child(segment_group(segments));
        content = content
            .child(mode_row)
            .child(
                div()
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::dimmed())
                    .child(t(modal.state.mode.description())),
            )
            .child(div().h(px(1.)).w_full().bg(theme::border()));

        if duplicates {
            content = content.child(
                div()
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::danger())
                    .child(format!(
                        "{} {}",
                        t("Each rule type can appear only once."),
                        if ordered {
                            t("Per step, remove or change the highlighted duplicates.")
                        } else {
                            t("In Simple mode, remove or change the highlighted duplicates.")
                        }
                    )),
            );
        }

        if ordered {
            let total = modal.state.conditions.len();
            for (index, condition) in modal.state.conditions.iter().enumerate() {
                content = content.child(self.scoutfish_condition_card(
                    index,
                    condition,
                    Some(index),
                    total == 1,
                    cx,
                ));
            }
            content = content.child(
                mini_button(
                    format!("+ {}", t("Add Step")),
                    "scoutfish-add-step".into(),
                    false,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| view.scoutfish_add_condition(cx))),
            );
        } else if let Some(condition) = modal.state.conditions.first() {
            content = content.child(self.scoutfish_condition_card(0, condition, None, true, cx));
        }

        content = content.child(div().h(px(1.)).w_full().bg(theme::border()));
        if modal.show_json {
            let title = if valid {
                t("Valid")
            } else if duplicates {
                t("Duplicates")
            } else {
                t("Empty")
            };
            let badge_color = if valid {
                theme::success()
            } else if duplicates {
                theme::danger()
            } else {
                theme::dimmed()
            };
            let json_text = match &json {
                Some(value) => serde_json::to_string_pretty(value).unwrap_or_default(),
                None if duplicates => t("// Resolve duplicate rule types above").to_string(),
                None => t("// Empty query — add rules above").to_string(),
            };
            content = content
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                                .font_weight(theme::WEIGHT_MEDIUM)
                                .child(t("Query Preview")),
                        )
                        .child(
                            div()
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(theme::RADIUS_SM))
                                .bg(badge_color.opacity(0.15))
                                .text_size(px(theme::scaled_font(theme::FONT_XS)))
                                .text_color(badge_color)
                                .child(title),
                        ),
                )
                .child(
                    div()
                        .id("scoutfish-json")
                        .debug_selector(|| "scoutfish-json".into())
                        .p(px(8.))
                        .rounded(px(theme::RADIUS_SM))
                        .bg(theme::background())
                        .border_1()
                        .border_color(theme::border())
                        .font_family("monospace")
                        .text_size(px(theme::scaled_font(11.)))
                        .text_color(theme::text())
                        .child(json_text),
                );
        }

        let mut footer = div().flex().flex_col().gap(px(8.));
        let mut left = div().flex().items_center().gap(px(6.));
        left = left
            .child(
                icon_mini_button(
                    "trash",
                    t("Clear All").to_string(),
                    "scoutfish-clear-all".into(),
                    false,
                    false,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| view.scoutfish_clear_all(cx))),
            )
            .child(
                mini_button(
                    if modal.show_json {
                        t("Hide Query").to_string()
                    } else {
                        t("Show Query").to_string()
                    },
                    "scoutfish-toggle-json".into(),
                    false,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| view.scoutfish_toggle_json(cx))),
            );
        let mut right = div().flex().flex_wrap().items_center().gap(px(6.));
        right = right
            .child(
                mini_button(
                    t("Cancel").to_string(),
                    "scoutfish-cancel".into(),
                    false,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.database_close_scoutfish_modal(cx);
                })),
            )
            .child(
                primary_button("scoutfish-apply", "Apply Search", "Apply Search")
                    .debug_selector(|| "scoutfish-apply".into())
                    .h(px(30.))
                    .px(px(10.))
                    .when(!valid, |b| b.opacity(0.5))
                    .when(valid, |b| {
                        b.on_click(cx.listener(|view, _, _, cx| view.scoutfish_apply(cx)))
                    }),
            );
        footer = footer
            .flex_none()
            .p(px(theme::SPACE_MD))
            .border_t_1()
            .border_color(theme::border())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(left)
                    .child(right),
            );

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .p(px(theme::SPACE_MD))
            .border_b_1()
            .border_color(theme::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("search", 18., theme::text()))
                    .child(
                        div()
                            .text_size(px(theme::scaled_font(theme::FONT_LG)))
                            .font_weight(theme::WEIGHT_BOLD)
                            .text_color(theme::text_bright())
                            .child(t("Advanced Search")),
                    ),
            )
            .child(
                icon_button("scoutfish-close", "x", "Close", false, 26.)
                    .debug_selector(|| "scoutfish-close".into())
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.database_close_scoutfish_modal(cx);
                    })),
            );
        Some(
            div()
                .id("scoutfish-modal")
                .debug_selector(|| "scoutfish-modal".into())
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::dim_black())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _, _, cx| view.database_close_scoutfish_modal(cx)),
                )
                .child(
                    crate::ui::dialog_card(900.)
                        .max_h(px(760.))
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(header)
                        .child(
                            div()
                                .id("scoutfish-scroll")
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(content),
                        )
                        .child(footer),
                ),
        )
    }

    fn database_games_pane(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let fields = &self.databases.game_filter_fields;
        let sides_active = view.filter_sides != Sides::WhiteBlack;
        let outcome_active = view.filter_outcome.is_some();
        let scoutfish_active = matches!(
            self.databases.filter_position,
            Some(PositionFilter::Scoutfish(_))
        );
        let position_active = self.databases.filter_position.is_some();
        let editor_open = self.databases.position_editor.open;
        let text_of = |field: &Entity<TextField>| field.read(cx).text().trim().to_string();
        let player1 = text_of(&fields.player1);
        let player2 = text_of(&fields.player2);
        let elo1_min = text_of(&fields.elo1_min);
        let elo1_max = text_of(&fields.elo1_max);
        let elo2_min = text_of(&fields.elo2_min);
        let elo2_max = text_of(&fields.elo2_max);
        let event = text_of(&fields.event);
        let from = text_of(&fields.from);
        let to = text_of(&fields.to);
        let mut active_summary: Vec<String> = Vec::new();
        if !player1.is_empty() {
            active_summary.push(format!("{}: {player1}", t("Player 1")));
        }
        if !player2.is_empty() {
            active_summary.push(format!("{}: {player2}", t("Player 2")));
        }
        if !elo1_min.is_empty() || !elo1_max.is_empty() {
            active_summary.push(format!("Elo 1: {elo1_min}–{elo1_max}"));
        }
        if !elo2_min.is_empty() || !elo2_max.is_empty() {
            active_summary.push(format!("Elo 2: {elo2_min}–{elo2_max}"));
        }
        if !event.is_empty() {
            active_summary.push(format!("{}: {event}", t("Event")));
        }
        if !from.is_empty() || !to.is_empty() {
            active_summary.push(format!("{}: {from}–{to}", t("Date")));
        }
        if sides_active {
            active_summary.push(format!(
                "{}: {}",
                t("Sides"),
                t(sides_label(&view.filter_sides))
            ));
        }
        if outcome_active {
            active_summary.push(format!(
                "{}: {}",
                t("Result"),
                outcome_cycle_label(&view.filter_outcome)
            ));
        }
        if position_active {
            active_summary.push(t("Position FEN").to_string());
        }
        let filters_active = !active_summary.is_empty();
        let toggle_color = if view.filters_open {
            theme::primary_light_text()
        } else {
            theme::text()
        };
        let toggle_label = if view.filters_open {
            t("Hide filters")
        } else {
            t("More filters")
        };
        let toggle_icon = if view.filters_open {
            "chevron-down"
        } else {
            "chevron-right"
        };
        let toggle = div()
            .id("db-filters-toggle")
            .debug_selector(|| "db-filters-toggle".into())
            .role(Role::Button)
            .aria_label(t(toggle_label))
            .aria_expanded(view.filters_open)
            .tab_index(0)
            .focus(|s| s.border_color(theme::focus_ring()))
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(30.))
            .px(px(9.))
            .rounded(px(theme::RADIUS_SM))
            .border_1()
            .border_color(if view.filters_open {
                theme::primary()
            } else {
                theme::border()
            })
            .bg(if view.filters_open {
                theme::primary_light()
            } else {
                theme::surface()
            })
            .cursor_pointer()
            .hover(|s| s.bg(theme::surface_hover()))
            .text_size(px(theme::scaled_font(theme::FONT_XS)))
            .text_color(toggle_color)
            .child(icon("filter", 14., toggle_color))
            .child(t(toggle_label))
            .child(icon(toggle_icon, 14., theme::dimmed()))
            .on_click(cx.listener(|view, _, window, cx| {
                view.focus.focus(window, cx);
                view.database_toggle_filters(cx);
            }));
        let mut header_row = div()
            .flex()
            .items_center()
            .flex_wrap()
            .content_start()
            .gap(px(6.))
            .w_full()
            .min_w_0()
            .child(toggle);
        if filters_active {
            let summary = format!("{}: {}", t("Active filters"), active_summary.join(" · "));
            header_row = header_row.child(
                div()
                    .id("db-filter-summary")
                    .debug_selector(|| "db-filter-summary".into())
                    .flex_1()
                    .min_w(px(80.))
                    .truncate()
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::dimmed())
                    .tooltip(tooltip_owned(summary.clone()))
                    .child(summary),
            );
        } else {
            header_row = header_row.child(div().flex_1());
        }
        header_row = header_row
            .child(
                button("Apply")
                    .debug_selector(|| "db-apply-filters".into())
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.focus.focus(window, cx);
                        view.database_apply_filters(cx);
                    })),
            )
            .child(
                button("Clear filters")
                    .debug_selector(|| "db-clear-filters".into())
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.focus.focus(window, cx);
                        view.database_clear_filters(cx);
                    })),
            );
        let filter_row = div()
            .flex()
            .flex_wrap()
            .content_start()
            .items_end()
            .gap(px(6.))
            .child(labeled_field("Player 1", fields.player1.clone(), 132.))
            .child(labeled_field("Player 2", fields.player2.clone(), 132.))
            .child(labeled_field("Elo 1 min", fields.elo1_min.clone(), 72.))
            .child(labeled_field("Elo 1 max", fields.elo1_max.clone(), 72.))
            .child(labeled_field("Elo 2 min", fields.elo2_min.clone(), 72.))
            .child(labeled_field("Elo 2 max", fields.elo2_max.clone(), 72.))
            .child(labeled_field("Event", fields.event.clone(), 136.))
            .child(labeled_field("From", fields.from.clone(), 86.))
            .child(labeled_field("To", fields.to.clone(), 86.))
            .child(
                chip_button(
                    "db-filter-sides",
                    format!("{}: {}", t("Sides"), t(sides_label(&view.filter_sides))),
                    sides_active,
                )
                .debug_selector(|| "db-filter-sides".into())
                .on_click(cx.listener(|view, _, window, cx| {
                    view.focus.focus(window, cx);
                    view.database_cycle_sides(cx);
                })),
            )
            .child(
                chip_button(
                    "db-filter-result",
                    format!(
                        "{}: {}",
                        t("Result"),
                        outcome_cycle_label(&view.filter_outcome)
                    ),
                    outcome_active,
                )
                .debug_selector(|| "db-filter-result".into())
                .on_click(cx.listener(|view, _, window, cx| {
                    view.focus.focus(window, cx);
                    view.database_cycle_outcome(cx);
                })),
            );
        let position_row = div()
            .flex()
            .flex_none()
            .items_end()
            .gap(px(6.))
            .flex_wrap()
            .content_start()
            .child(labeled_field("Position FEN", fields.position.clone(), 490.))
            .child(
                chip_button(
                    "db-position-editor-toggle",
                    if editor_open {
                        t("Hide board").to_string()
                    } else {
                        t("Edit board").to_string()
                    },
                    editor_open,
                )
                .debug_selector(|| "db-position-editor-toggle".into())
                .on_click(cx.listener(|view, _, window, cx| {
                    view.focus.focus(window, cx);
                    view.database_toggle_position_editor(cx);
                })),
            )
            .child(
                chip_button(
                    if scoutfish_active {
                        "db-scoutfish-active"
                    } else {
                        "db-advanced-search"
                    },
                    if scoutfish_active {
                        t("Advanced search active").to_string()
                    } else {
                        t("Advanced Search").to_string()
                    },
                    scoutfish_active,
                )
                .debug_selector(|| {
                    if scoutfish_active {
                        "db-scoutfish-active".into()
                    } else {
                        "db-advanced-search".into()
                    }
                })
                .on_click(cx.listener(|view, _, window, cx| {
                    view.focus.focus(window, cx);
                    view.database_open_scoutfish_modal(cx);
                })),
            )
            .when(position_active, |d| {
                d.child(
                    mini_button(
                        t("Clear position").to_string(),
                        "db-clear-position".into(),
                        false,
                        true,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.database_clear_position_filter(cx);
                    })),
                )
            });
        let mut filters = card()
            .id("db-games-filters")
            .debug_selector(|| "db-games-filters".into())
            .flex_none()
            .gap(px(6.))
            .p(px(8.))
            .child(header_row);
        if view.filters_open {
            filters = filters.max_h(px(480.)).overflow_y_scroll().child(
                div()
                    .id("db-games-filters-body")
                    .debug_selector(|| "db-games-filters-body".into())
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(filter_row)
                    .child(position_row),
            );
            if editor_open {
                filters = filters.child(self.position_editor_panel(cx));
            }
        }
        let count = view.games_count.unwrap_or(view.games.len() as i32);
        let selected_count = view.games_selection.ids.len();
        let mut count_row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .flex_wrap()
            .content_start()
            .px(px(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::dimmed())
                    .child(format!("{} {}", format_number(count), t("games")))
                    .when(view.games_loading, |d| d.child(t("Loading…"))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .flex_wrap()
                    .content_start()
                    .when(selected_count > 0, |d| {
                        d.child(
                            div()
                                .text_size(px(theme::scaled_font(theme::FONT_XS)))
                                .text_color(theme::text())
                                .child(format!("{} {}", selected_count, t("selected"))),
                        )
                        .child(
                            icon_button("db-clear-selection", "x", "Clear selection", false, 24.)
                                .debug_selector(|| "db-clear-selection".into())
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.database_clear_selection(cx);
                                })),
                        )
                        .child(
                            button("Export to PGN")
                                .h(px(26.))
                                .px(px(8.))
                                .debug_selector(|| "db-export-selection".into())
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.focus.focus(window, cx);
                                    view.database_export_selection_picker(cx);
                                })),
                        )
                        .child(
                            button("Copy to database…")
                                .h(px(26.))
                                .px(px(8.))
                                .debug_selector(|| "db-copy-selection".into())
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.focus.focus(window, cx);
                                    view.database_copy_selection_dialog(cx);
                                })),
                        )
                        .child(
                            button("Delete selected")
                                .h(px(26.))
                                .px(px(8.))
                                .text_color(theme::danger())
                                .border_color(theme::danger().opacity(0.6))
                                .debug_selector(|| "db-delete-selection".into())
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.focus.focus(window, cx);
                                    view.database_delete_selection_dialog(cx);
                                })),
                        )
                    })
                    .child(
                        button("Select all matching")
                            .h(px(26.))
                            .px(px(8.))
                            .debug_selector(|| "db-select-all".into())
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.focus.focus(window, cx);
                                view.database_select_all_matching(cx);
                            })),
                    ),
            );
        if !view.games_error.is_empty() {
            count_row = count_row.child(alert_box(
                view.games_error.clone(),
                theme::danger(),
                Some("alert-triangle"),
            ));
        }
        let active_sort = view.games_sort.clone();
        let active_dir = view.games_direction.clone();
        let header = div()
            .flex()
            .items_center()
            .h(px(scaled_layout(32.)))
            .px(px(6.))
            .gap(px(4.))
            .flex_none()
            .border_b_1()
            .border_color(theme::border())
            .bg(theme::background())
            .child(div().w(px(scaled_layout(24.))).flex_none())
            .child(self.sort_header_cell(
                "db-sort-white",
                "White",
                active_sort == GameSort::WhiteElo,
                &active_dir,
                true,
                None,
                false,
                cx,
                |view, cx| view.database_sort_games(GameSort::WhiteElo, cx),
            ))
            .child(self.sort_header_cell(
                "db-sort-black",
                "Black",
                active_sort == GameSort::BlackElo,
                &active_dir,
                true,
                None,
                false,
                cx,
                |view, cx| view.database_sort_games(GameSort::BlackElo, cx),
            ))
            .child(self.sort_header_cell(
                "db-sort-date",
                "Date",
                active_sort == GameSort::Date,
                &active_dir,
                false,
                Some(78.),
                false,
                cx,
                |view, cx| view.database_sort_games(GameSort::Date, cx),
            ))
            .child(self.header_cell(t("Result").to_string(), false, Some(48.), false))
            .child(self.header_cell(t("Event").to_string(), true, None, false))
            .child(self.sort_header_cell(
                "db-sort-plies",
                "Plies",
                active_sort == GameSort::PlyCount,
                &active_dir,
                false,
                Some(42.),
                false,
                cx,
                |view, cx| view.database_sort_games(GameSort::PlyCount, cx),
            ))
            .child(self.header_cell(t("Site").to_string(), true, None, false));
        let table_body: Div = if view.games.is_empty() {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .text_color(theme::dimmed())
                .child(if view.games_loading {
                    t("Loading…")
                } else {
                    t("No games found")
                })
        } else {
            let rows = cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let snapshot: Vec<(usize, NormalizedGame, bool, bool)> = {
                    let Some(view) = this.databases.view.as_ref() else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|index| {
                            view.games.get(index).map(|game| {
                                (
                                    index,
                                    game.clone(),
                                    view.selected_game == Some(index),
                                    view.games_selection.ids.contains(&game.id),
                                )
                            })
                        })
                        .collect()
                };
                snapshot
                    .into_iter()
                    .map(|(index, game, selected, checked)| {
                        this.database_game_row(index, &game, selected, checked, cx)
                    })
                    .collect()
            });
            let list = div().relative().flex().flex_1().min_h_0().min_w_0().child(
                uniform_list("db-games-list", view.games.len(), rows)
                    .size_full()
                    .track_scroll(&self.databases.game_scroll),
            );
            if crate::perf::enabled() {
                list.child(crate::perf::scroll_bounds_probe())
            } else {
                list
            }
        };
        let total = view.games_count.unwrap_or(view.games.len() as i32).max(0);
        let page_size = view.games_page_size.max(1);
        let pages = ((total + page_size - 1) / page_size).max(1);
        let pagination =
            self.pagination_bar(view.games_page, pages, total, page_size, view.tab, cx);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(6.))
            .child(filters)
            .child(count_row)
            .child(
                card()
                    .flex_1()
                    .min_h_0()
                    .flex_col()
                    .overflow_hidden()
                    .child(header)
                    .child(table_body)
                    .child(pagination),
            )
    }

    fn pagination_bar(
        &self,
        page: i32,
        pages: i32,
        total: i32,
        page_size: i32,
        tab: DbTab,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .flex_wrap()
            .content_start()
            .px(px(8.))
            .py(px(6.))
            .flex_none()
            .border_t_1()
            .border_color(theme::border())
            .text_size(px(theme::scaled_font(theme::FONT_XS)))
            .text_color(theme::dimmed());
        let mut sizes = div().flex().items_center().gap(px(4.));
        for size in [10, 25, 50] {
            let active = page_size == size;
            sizes = sizes.child(
                chip_button(
                    match size {
                        10 => "db-page-size-10",
                        25 => "db-page-size-25",
                        _ => "db-page-size-50",
                    },
                    size.to_string(),
                    active,
                )
                .debug_selector(move || format!("db-page-size-{size}"))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.databases.view.is_none() {
                        return;
                    }
                    match tab {
                        DbTab::Games => view.database_games_page_size(size, cx),
                        DbTab::Players => view.database_players_page_size(size, cx),
                        DbTab::Tournaments => view.database_tournaments_page_size(size, cx),
                    }
                })),
            );
        }
        row = row
            .child(sizes)
            .child(div().child(format!(
                "{} {} / {} · {} {}",
                t("Page"),
                page,
                pages,
                format_number(total),
                t("games")
            )))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        icon_button("db-page-prev", "chevron-left", "Previous page", false, 26.)
                            .debug_selector(|| "db-page-prev".into())
                            .when(page <= 1, |d| d.opacity(0.35))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if page <= 1 {
                                    return;
                                }
                                match tab {
                                    DbTab::Games => view.database_games_page(page - 1, cx),
                                    DbTab::Players => view.database_players_page(page - 1, cx),
                                    DbTab::Tournaments => {
                                        view.database_tournaments_page(page - 1, cx)
                                    }
                                }
                            })),
                    )
                    .child(
                        icon_button("db-page-next", "chevron-right", "Next page", false, 26.)
                            .debug_selector(|| "db-page-next".into())
                            .when(page >= pages, |d| d.opacity(0.35))
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if page >= pages {
                                    return;
                                }
                                match tab {
                                    DbTab::Games => view.database_games_page(page + 1, cx),
                                    DbTab::Players => view.database_players_page(page + 1, cx),
                                    DbTab::Tournaments => {
                                        view.database_tournaments_page(page + 1, cx)
                                    }
                                }
                            })),
                    ),
            );
        row
    }

    pub(crate) fn database_players_page_size(&mut self, size: i32, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view {
            view.players_page_size = size.max(1);
            view.players_page = 1;
        }
        self.reload_players(cx);
        cx.notify();
    }

    pub(crate) fn database_tournaments_page_size(&mut self, size: i32, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.databases.view {
            view.tournaments_page_size = size.max(1);
            view.tournaments_page = 1;
        }
        self.reload_tournaments(cx);
        cx.notify();
    }

    fn database_players_pane(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let filters = card().flex_none().p(px(8.)).gap(px(6.)).child(
            div()
                .flex()
                .flex_wrap()
                .content_start()
                .items_end()
                .gap(px(6.))
                .child(labeled_field_flex(
                    "Search",
                    self.databases.players_search.clone(),
                ))
                .child(labeled_field(
                    "Min ELO",
                    self.databases.player_filter_fields.min_elo.clone(),
                    96.,
                ))
                .child(labeled_field(
                    "Max ELO",
                    self.databases.player_filter_fields.max_elo.clone(),
                    96.,
                ))
                .child(
                    button("Apply")
                        .debug_selector(|| "db-players-apply".into())
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.focus.focus(window, cx);
                            view.database_apply_player_filters(cx);
                        })),
                ),
        );
        let active_sort = view.players_sort.clone();
        let active_dir = view.players_direction.clone();
        let header = div()
            .flex()
            .items_center()
            .h(px(scaled_layout(32.)))
            .px(px(6.))
            .gap(px(4.))
            .flex_none()
            .border_b_1()
            .border_color(theme::border())
            .bg(theme::background())
            .child(self.sort_header_cell(
                "db-sort-player-name",
                "Name",
                active_sort == PlayerSort::Name,
                &active_dir,
                true,
                None,
                false,
                cx,
                |view, cx| view.database_players_sort(PlayerSort::Name, cx),
            ))
            .child(self.sort_header_cell(
                "db-sort-player-elo",
                "Elo",
                active_sort == PlayerSort::Elo,
                &active_dir,
                false,
                Some(80.),
                false,
                cx,
                |view, cx| view.database_players_sort(PlayerSort::Elo, cx),
            ));
        let body: Div = if view.players.is_empty() {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .text_color(theme::dimmed())
                .child(if view.players_loading {
                    t("Loading…").to_string()
                } else if !view.players_error.is_empty() {
                    view.players_error.clone()
                } else {
                    t("No players found").to_string()
                })
        } else {
            let rows = cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let snapshot: Vec<(usize, Player, bool)> = {
                    let Some(view) = this.databases.view.as_ref() else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|index| {
                            view.players.get(index).map(|player| {
                                (index, player.clone(), view.selected_player == Some(index))
                            })
                        })
                        .collect()
                };
                snapshot
                    .into_iter()
                    .map(|(index, player, selected)| {
                        this.database_player_row(index, &player, selected, cx)
                    })
                    .collect()
            });
            div().flex().flex_1().min_h_0().min_w_0().child(
                uniform_list("db-players-list", view.players.len(), rows)
                    .size_full()
                    .track_scroll(&self.databases.player_scroll),
            )
        };
        let total = view
            .players_count
            .unwrap_or(view.players.len() as i32)
            .max(0);
        let page_size = view.players_page_size.max(1);
        let pages = ((total + page_size - 1) / page_size).max(1);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(6.))
            .child(filters)
            .when(!view.players_error.is_empty(), |d| {
                d.child(alert_box(
                    view.players_error.clone(),
                    theme::danger(),
                    Some("alert-triangle"),
                ))
            })
            .child(
                card()
                    .flex_1()
                    .min_h_0()
                    .flex_col()
                    .overflow_hidden()
                    .child(header)
                    .child(body)
                    .child(self.pagination_bar(
                        view.players_page,
                        pages,
                        total,
                        page_size,
                        DbTab::Players,
                        cx,
                    )),
            )
    }

    fn database_tournaments_pane(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let filters = card().flex_none().p(px(8.)).gap(px(6.)).child(
            div()
                .flex()
                .flex_wrap()
                .content_start()
                .items_end()
                .gap(px(6.))
                .child(labeled_field_flex(
                    "Search",
                    self.databases.tournaments_search.clone(),
                )),
        );
        let active_sort = view.tournaments_sort.clone();
        let active_dir = view.tournaments_direction.clone();
        let header = div()
            .flex()
            .items_center()
            .h(px(scaled_layout(32.)))
            .px(px(6.))
            .gap(px(4.))
            .flex_none()
            .border_b_1()
            .border_color(theme::border())
            .bg(theme::background())
            .child(self.sort_header_cell(
                "db-sort-event-name",
                "Name",
                active_sort == TournamentSort::Name,
                &active_dir,
                true,
                None,
                false,
                cx,
                |view, cx| view.database_tournaments_sort(TournamentSort::Name, cx),
            ))
            .child(self.sort_header_cell(
                "db-sort-event-games",
                "Games",
                active_sort == TournamentSort::GamesCount,
                &active_dir,
                false,
                Some(80.),
                false,
                cx,
                |view, cx| view.database_tournaments_sort(TournamentSort::GamesCount, cx),
            ));
        let body: Div = if view.tournaments.is_empty() {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .text_color(theme::dimmed())
                .child(if view.tournaments_loading {
                    t("Loading…").to_string()
                } else if !view.tournaments_error.is_empty() {
                    view.tournaments_error.clone()
                } else {
                    t("No tournaments found").to_string()
                })
        } else {
            let rows = cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let snapshot: Vec<(usize, Event, bool)> = {
                    let Some(view) = this.databases.view.as_ref() else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|index| {
                            view.tournaments.get(index).map(|event| {
                                (
                                    index,
                                    event.clone(),
                                    view.selected_tournament == Some(index),
                                )
                            })
                        })
                        .collect()
                };
                snapshot
                    .into_iter()
                    .map(|(index, event, selected)| {
                        this.database_tournament_row(index, &event, selected, cx)
                    })
                    .collect()
            });
            div().flex().flex_1().min_h_0().min_w_0().child(
                uniform_list("db-tournaments-list", view.tournaments.len(), rows)
                    .size_full()
                    .track_scroll(&self.databases.tournament_scroll),
            )
        };
        let total = view
            .tournaments_count
            .unwrap_or(view.tournaments.len() as i32)
            .max(0);
        let page_size = view.tournaments_page_size.max(1);
        let pages = ((total + page_size - 1) / page_size).max(1);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap(px(6.))
            .child(filters)
            .when(!view.tournaments_error.is_empty(), |d| {
                d.child(alert_box(
                    view.tournaments_error.clone(),
                    theme::danger(),
                    Some("alert-triangle"),
                ))
            })
            .child(
                card()
                    .flex_1()
                    .min_h_0()
                    .flex_col()
                    .overflow_hidden()
                    .child(header)
                    .child(body)
                    .child(self.pagination_bar(
                        view.tournaments_page,
                        pages,
                        total,
                        page_size,
                        DbTab::Tournaments,
                        cx,
                    )),
            )
    }

    fn database_game_preview(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let container = card().flex_1().min_h_0().overflow_hidden();
        let Some(index) = view.selected_game else {
            return container.child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_size(px(theme::scaled_font(theme::FONT_SM)))
                    .text_color(theme::dimmed())
                    .child(t("No game selected")),
            );
        };
        let Some(game) = view.games.get(index).cloned() else {
            return container.child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_size(px(theme::scaled_font(theme::FONT_SM)))
                    .text_color(theme::dimmed())
                    .child(t("No game selected")),
            );
        };
        let symbols = self.notation_symbols();
        let mut body = div()
            .id("db-game-preview-body")
            .flex()
            .flex_col()
            .gap(px(8.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(theme::SPACE_SM));
        body = body
            .child(self.database_game_header(&game))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        button("Analyze game")
                            .debug_selector(|| "db-analyze-game".into())
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.focus.focus(window, cx);
                                view.database_open_game_index(index, cx);
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .when(!view.managed, |d| {
                                d.child(badge(t("Read-only").to_string(), theme::dimmed()))
                            })
                            .when(view.managed, |d| {
                                let file = view.path.clone();
                                let title = view.title.clone();
                                d.child(
                                    icon_button(
                                        "db-delete-game",
                                        "trash",
                                        "Delete game",
                                        false,
                                        28.,
                                    )
                                    .debug_selector(|| "db-delete-game".into())
                                    .on_click(cx.listener(
                                        move |view, _, window, cx| {
                                            view.focus.focus(window, cx);
                                            view.database_request_delete_game(
                                                file.clone(),
                                                game.id,
                                                title.clone(),
                                                cx,
                                            );
                                        },
                                    )),
                                )
                            }),
                    ),
            )
            .child(div().h(px(1.)).bg(theme::border()));
        if let Some(tree) = &view.preview_tree {
            body = body
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .child(self.database_preview_board(tree, 220.)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(
                            icon_button(
                                "db-preview-prev",
                                "chevron-left",
                                "Previous move",
                                false,
                                26.,
                            )
                            .debug_selector(|| "db-preview-prev".into())
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.database_preview_nav(true, cx);
                            })),
                        )
                        .child(
                            div()
                                .text_size(px(theme::scaled_font(theme::FONT_XS)))
                                .text_color(theme::dimmed())
                                .child(t("Moves")),
                        )
                        .child(
                            icon_button(
                                "db-preview-next",
                                "chevron-right",
                                "Next move",
                                false,
                                26.,
                            )
                            .debug_selector(|| "db-preview-next".into())
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.database_preview_nav(false, cx);
                            })),
                        ),
                );
            let tokens = crate::pages::board::inline_moves_with(tree, symbols);
            let current = tree.current();
            let mut moves = div()
                .id("db-preview-moves")
                .flex()
                .flex_wrap()
                .content_start()
                .items_center()
                .gap(px(2.))
                .max_h(px(160.))
                .overflow_y_scroll()
                .p(px(6.))
                .rounded(px(theme::RADIUS_SM))
                .border_1()
                .border_color(theme::border())
                .bg(theme::background())
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .text_color(theme::text());
            for token in tokens {
                match token.id {
                    None => {
                        moves = moves.child(
                            div()
                                .px(px(2.))
                                .text_color(theme::dimmed())
                                .child(token.text),
                        );
                    }
                    Some(id) => {
                        let selected = id == current;
                        moves = moves.child(
                            div()
                                .id(("db-preview-move", id))
                                .role(Role::Button)
                                .aria_label(token.aria)
                                .aria_selected(selected)
                                .tab_index(0)
                                .px(px(4.))
                                .py(px(2.))
                                .rounded(px(theme::RADIUS_SM))
                                .cursor_pointer()
                                .when(selected, |d| d.bg(theme::surface_hover()))
                                .hover(|d| d.bg(theme::surface_hover()))
                                .child(token.text)
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.database_preview_move(id, cx);
                                })),
                        );
                    }
                }
            }
            body = body.child(moves);
        }
        container.child(body)
    }

    fn database_player_preview(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let container = card().flex_1().min_h_0().overflow_hidden();
        let Some(name) = view.selected_player_name.clone() else {
            return container.child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_size(px(theme::scaled_font(theme::FONT_SM)))
                    .text_color(theme::dimmed())
                    .child(t("No player selected")),
            );
        };
        let mut body = div()
            .id("db-player-preview-body")
            .flex()
            .flex_col()
            .gap(px(8.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(theme::SPACE_SM));
        if view.player_info_loading {
            let fraction = view.player_progress.unwrap_or(0.) as f32 / 100.;
            body = body
                .child(
                    div()
                        .text_size(px(theme::scaled_font(theme::FONT_SM)))
                        .text_color(theme::text())
                        .child(t("Processing player data...")),
                )
                .child(progress_bar(Some(fraction)));
        } else if !view.player_info_error.is_empty() {
            body = body.child(alert_box(
                view.player_info_error.clone(),
                theme::danger(),
                Some("alert-triangle"),
            ));
        } else if let Some(info) = &view.player_info {
            if info.site_stats_data.is_empty() {
                body = body
                    .child(
                        div()
                            .text_size(px(theme::scaled_font(theme::FONT_LG)))
                            .font_weight(theme::WEIGHT_BOLD)
                            .text_color(theme::text_bright())
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(theme::scaled_font(theme::FONT_SM)))
                            .text_color(theme::dimmed())
                            .child(t("No games found")),
                    );
            } else {
                body = body.child(self.player_card_panel(
                    crate::player_card::PlayerCardSource::Database,
                    crate::player_card::PlayerCardData {
                        name: &name,
                        sites: &info.site_stats_data,
                        is_database: true,
                        websites: Vec::new(),
                        opening_file: Some(view.path.clone()),
                    },
                    cx,
                ));
            }
        }
        container.child(body)
    }
}

fn format_points(points: f64) -> String {
    if (points - points.round()).abs() < f64::EPSILON {
        format!("{:.0}", points)
    } else {
        format!("{points:.1}")
    }
}

impl Workspace {
    fn header_cell(
        &self,
        label: String,
        flex_1: bool,
        width: Option<f32>,
        align_right: bool,
    ) -> Div {
        let mut cell = div()
            .flex()
            .items_center()
            .h_full()
            .px(px(4.))
            .text_size(px(theme::scaled_font(theme::FONT_XS)))
            .font_weight(theme::WEIGHT_MEDIUM)
            .text_color(theme::dimmed())
            .child(label);
        if flex_1 {
            cell = cell.flex_1().min_w_0();
        }
        if let Some(width) = width {
            cell = cell.w(px(scaled_layout(width))).flex_none();
        }
        if align_right {
            cell = cell.justify_end();
        }
        cell
    }

    #[allow(clippy::too_many_arguments)]
    fn sort_header_cell(
        &self,
        id: &'static str,
        label: &'static str,
        active: bool,
        direction: &SortDirection,
        flex_1: bool,
        width: Option<f32>,
        align_right: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Workspace, &mut Context<Workspace>) + 'static,
    ) -> Stateful<Div> {
        let arrow = if active {
            Some(match direction {
                SortDirection::Asc => "arrow-up-right",
                SortDirection::Desc => "arrow-down-right",
            })
        } else {
            None
        };
        let color = if active {
            theme::text_bright()
        } else {
            theme::dimmed()
        };
        let mut cell = div()
            .id(id)
            .role(Role::ColumnHeader)
            .aria_label(t(label))
            .tab_index(0)
            .focus(|s| s.border_1().border_color(theme::focus_ring()))
            .flex()
            .items_center()
            .gap(px(3.))
            .h_full()
            .px(px(4.))
            .cursor_pointer()
            .rounded(px(theme::RADIUS_XS))
            .hover(|s| s.bg(theme::surface_hover()))
            .text_size(px(theme::scaled_font(theme::FONT_XS)))
            .font_weight(theme::WEIGHT_MEDIUM)
            .text_color(color)
            .child(t(label))
            .when_some(arrow, |d, arrow| d.child(icon(arrow, 12., color)))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.focus.focus(window, cx);
                action(view, cx);
            }));
        if flex_1 {
            cell = cell.flex_1().min_w_0();
        }
        if let Some(width) = width {
            cell = cell.w(px(scaled_layout(width))).flex_none();
        }
        if align_right {
            cell = cell.justify_end();
        }
        cell
    }

    fn database_game_row(
        &self,
        index: usize,
        game: &NormalizedGame,
        selected: bool,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = game.id;
        let label = format!(
            "{} {} vs {} {}, {} {}",
            game.white,
            game.white_elo.unwrap_or_default(),
            game.black,
            game.black_elo.unwrap_or_default(),
            outcome_text(&game.result),
            game.date.clone().unwrap_or_default()
        );
        let mut row = div()
            .id(("db-game-row", index))
            .debug_selector(move || format!("db-game-row-{index}"))
            .role(Role::Row)
            .aria_label(label)
            .aria_selected(selected)
            .tab_index(0)
            .focus(|s| s.border_1().border_color(theme::focus_ring()))
            .flex()
            .items_center()
            .w_full()
            .h(px(scaled_layout(GAME_ROW_HEIGHT)))
            .px(px(6.))
            .gap(px(4.))
            .border_b_1()
            .border_color(theme::border_subtle())
            .cursor_pointer()
            .when(selected, |d| d.bg(theme::primary_light()))
            .when(!selected, |d| d.hover(|s| s.bg(theme::surface_hover())))
            .on_click(
                cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                    view.focus.focus(window, cx);
                    if event.click_count() >= 2 {
                        view.database_open_game_index(index, cx);
                    } else {
                        view.database_select_game(index, cx);
                    }
                }),
            );
        let checkbox = div()
            .id(("db-game-check", id as usize))
            .debug_selector(move || format!("db-game-check-{id}"))
            .role(Role::CheckBox)
            .aria_label(format!(
                "{} {} {}",
                t("Select game"),
                game.white,
                game.black
            ))
            .aria_toggled(if checked {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .tab_index(0)
            .flex()
            .items_center()
            .justify_center()
            .size(px(scaled_layout(16.)))
            .flex_none()
            .rounded(px(theme::RADIUS_XS))
            .border_1()
            .border_color(if checked {
                theme::primary()
            } else {
                theme::border()
            })
            .bg(if checked {
                theme::primary()
            } else {
                theme::background()
            })
            .cursor_pointer()
            .when(checked, |d| {
                d.child(div().size(px(8.)).rounded(px(1.)).bg(theme::text_bright()))
            })
            .on_click(cx.listener(move |view, _, window, cx| {
                cx.stop_propagation();
                view.focus.focus(window, cx);
                view.database_toggle_game_selected(id, cx);
            }));
        row = row.child(
            div()
                .w(px(scaled_layout(24.)))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(checkbox),
        );
        let white_elo = game
            .white_elo
            .map(|elo| {
                if elo == 0 {
                    t("Unrated").to_string()
                } else {
                    elo.to_string()
                }
            })
            .unwrap_or_else(|| t("Unrated").to_string());
        let black_elo = game
            .black_elo
            .map(|elo| {
                if elo == 0 {
                    t("Unrated").to_string()
                } else {
                    elo.to_string()
                }
            })
            .unwrap_or_else(|| t("Unrated").to_string());
        row = row
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .px(px(4.))
                    .child(ellipsis_text(
                        if game.white.trim().is_empty() {
                            "?"
                        } else {
                            game.white.trim()
                        },
                        theme::FONT_SM,
                        theme::text_bright(),
                    ))
                    .child(
                        div()
                            .text_size(px(theme::scaled_font(theme::FONT_XS)))
                            .text_color(theme::dimmed())
                            .child(white_elo),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .px(px(4.))
                    .child(ellipsis_text(
                        if game.black.trim().is_empty() {
                            "?"
                        } else {
                            game.black.trim()
                        },
                        theme::FONT_SM,
                        theme::text_bright(),
                    ))
                    .child(
                        div()
                            .text_size(px(theme::scaled_font(theme::FONT_XS)))
                            .text_color(theme::dimmed())
                            .child(black_elo),
                    ),
            )
            .child(
                div()
                    .w(px(scaled_layout(78.)))
                    .flex_none()
                    .px(px(4.))
                    .truncate()
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::text())
                    .child(game.date.clone().unwrap_or_else(|| "—".into())),
            )
            .child(
                div()
                    .w(px(scaled_layout(48.)))
                    .flex_none()
                    .px(px(4.))
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::text_bright())
                    .child(result_display(&game.result)),
            )
            .child(div().flex_1().min_w_0().px(px(4.)).child(ellipsis_text(
                if game.event.trim().is_empty() {
                    "—"
                } else {
                    game.event.trim()
                },
                theme::FONT_XS,
                theme::text(),
            )))
            .child(
                div()
                    .w(px(scaled_layout(42.)))
                    .flex_none()
                    .px(px(4.))
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::text())
                    .child(
                        game.ply_count
                            .map(|count| count.to_string())
                            .unwrap_or_else(|| "—".into()),
                    ),
            )
            .child(div().flex_1().min_w_0().px(px(4.)).child(ellipsis_text(
                if game.site.trim().is_empty() {
                    "—"
                } else {
                    game.site.trim()
                },
                theme::FONT_XS,
                theme::dimmed(),
            )));
        row
    }

    fn database_player_row(
        &self,
        index: usize,
        player: &Player,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = player.name.clone().unwrap_or_default();
        div()
            .id(("db-player-row", index))
            .debug_selector(move || format!("db-player-row-{index}"))
            .role(Role::Row)
            .aria_label(name.clone())
            .aria_selected(selected)
            .tab_index(0)
            .focus(|s| s.border_1().border_color(theme::focus_ring()))
            .flex()
            .items_center()
            .w_full()
            .h(px(scaled_layout(PLAYER_ROW_HEIGHT)))
            .px(px(6.))
            .gap(px(4.))
            .border_b_1()
            .border_color(theme::border_subtle())
            .cursor_pointer()
            .when(selected, |d| d.bg(theme::primary_light()))
            .when(!selected, |d| d.hover(|s| s.bg(theme::surface_hover())))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.focus.focus(window, cx);
                view.database_select_player(index, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(4.))
                    .truncate()
                    .text_size(px(theme::scaled_font(theme::FONT_SM)))
                    .text_color(theme::text_bright())
                    .child(name),
            )
            .child(
                div()
                    .w(px(scaled_layout(80.)))
                    .flex_none()
                    .px(px(4.))
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::text())
                    .child(
                        player
                            .elo
                            .map(|elo| elo.to_string())
                            .unwrap_or_else(|| "—".into()),
                    ),
            )
    }

    fn database_tournament_row(
        &self,
        index: usize,
        event: &Event,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = event.name.clone().unwrap_or_default();
        div()
            .id(("db-tournament-row", index))
            .debug_selector(move || format!("db-tournament-row-{index}"))
            .role(Role::Row)
            .aria_label(name.clone())
            .aria_selected(selected)
            .tab_index(0)
            .focus(|s| s.border_1().border_color(theme::focus_ring()))
            .flex()
            .items_center()
            .w_full()
            .h(px(scaled_layout(TOURNAMENT_ROW_HEIGHT)))
            .px(px(6.))
            .gap(px(4.))
            .border_b_1()
            .border_color(theme::border_subtle())
            .cursor_pointer()
            .when(selected, |d| d.bg(theme::primary_light()))
            .when(!selected, |d| d.hover(|s| s.bg(theme::surface_hover())))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.focus.focus(window, cx);
                view.database_select_tournament(index, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(4.))
                    .truncate()
                    .text_size(px(theme::scaled_font(theme::FONT_SM)))
                    .text_color(theme::text_bright())
                    .child(if name.trim().is_empty() {
                        "—".to_string()
                    } else {
                        name
                    }),
            )
            .child(
                div()
                    .w(px(scaled_layout(80.)))
                    .flex_none()
                    .px(px(4.))
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::text())
                    .child(format_number(event.games_count)),
            )
    }

    fn database_tournament_game_row(
        &self,
        id: i32,
        game: &NormalizedGame,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let white = if game.white.trim().is_empty() {
            "?"
        } else {
            game.white.trim()
        };
        let black = if game.black.trim().is_empty() {
            "?"
        } else {
            game.black.trim()
        };
        div()
            .id(("db-tournament-game", id as usize))
            .debug_selector(move || format!("db-tournament-game-{id}"))
            .role(Role::Row)
            .aria_label(format!("{white} vs {black}"))
            .tab_index(0)
            .focus(|s| s.border_1().border_color(theme::focus_ring()))
            .flex()
            .items_center()
            .w_full()
            .gap(px(4.))
            .h(px(scaled_layout(34.)))
            .px(px(6.))
            .border_b_1()
            .border_color(theme::border_subtle())
            .cursor_pointer()
            .hover(|s| s.bg(theme::surface_hover()))
            .on_click(cx.listener(move |view, _, window, cx| {
                view.focus.focus(window, cx);
                view.database_open_tournament_game(id, cx);
            }))
            .child(icon("eye", 14., theme::primary_light_text()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::text_bright())
                    .child(format!("{white} – {black}")),
            )
            .child(
                div()
                    .w(px(scaled_layout(72.)))
                    .flex_none()
                    .truncate()
                    .text_size(px(theme::scaled_font(10.)))
                    .text_color(theme::dimmed())
                    .child(game.date.clone().unwrap_or_default()),
            )
            .child(
                div()
                    .w(px(scaled_layout(34.)))
                    .flex_none()
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::text())
                    .child(result_display(&game.result)),
            )
    }

    fn database_preview_board(&self, tree: &Tree, width: f32) -> Div {
        let (light, dark) = self.theme.colors();
        let piece_set = self.piece_set();
        let board_image = crate::board_images::background_path(&self.preferences.board_image);
        let pieces = position(&tree.fen());
        let last = crate::pages::board::last_move_squares(tree);
        let side = px(width / 8.);
        let side_px = f32::from(side);
        let mut board = div()
            .relative()
            .flex()
            .flex_col()
            .size(px(width))
            .flex_none()
            .rounded(px(theme::RADIUS_SM))
            .overflow_hidden()
            .border_1()
            .border_color(theme::border());
        if let Some(path) = board_image {
            board = board.child(gpui::img(path).absolute().inset_0().size_full());
        }
        for rank in 0..8 {
            let mut row = div().flex().h(side);
            for file in 0..8 {
                let i = index(rank * 8 + file, false);
                let piece = pieces[i];
                let base = if (rank + file) % 2 == 0 { light } else { dark };
                let is_last = last.is_some_and(|(from, to)| from == i || to == i);
                let color = if is_last {
                    theme::mix(base, theme::BLUE_5, theme::LAST_MOVE_ALPHA)
                } else {
                    base
                };
                let mut tile = div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(side)
                    .when(board_image.is_none() || is_last, |t| {
                        t.bg(if board_image.is_some() {
                            gpui::rgb(color).opacity(0.55)
                        } else {
                            gpui::rgb(color)
                        })
                    });
                if piece != ' ' {
                    tile = tile.child(gpui::img(piece_path(piece_set, piece)).size(px(side_px)));
                }
                row = row.child(tile);
            }
            board = board.child(row);
        }
        board
    }

    fn database_game_header(&self, game: &NormalizedGame) -> Div {
        let white_elo = game
            .white_elo
            .filter(|elo| *elo > 0)
            .map(|elo| format!(" ({elo})"))
            .unwrap_or_else(|| format!(" ({})", t("Unrated")));
        let black_elo = game
            .black_elo
            .filter(|elo| *elo > 0)
            .map(|elo| format!(" ({elo})"))
            .unwrap_or_else(|| format!(" ({})", t("Unrated")));
        let mut details = Vec::new();
        if !game.event.trim().is_empty() {
            details.push(game.event.trim().to_string());
        }
        if !game.site.trim().is_empty() {
            details.push(game.site.trim().to_string());
        }
        if let Some(date) = &game.date
            && !date.trim().is_empty()
        {
            details.push(date.clone());
        }
        if let Some(round) = &game.round
            && !round.trim().is_empty()
        {
            details.push(format!("{} {round}", t("Round")));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(12.))
                                    .rounded(px(2.))
                                    .border_1()
                                    .border_color(theme::border())
                                    .bg(gpui::rgb(theme::DARK_0)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(theme::scaled_font(theme::FONT_SM)))
                                    .font_weight(theme::WEIGHT_SEMIBOLD)
                                    .text_color(theme::text_bright())
                                    .child(format!(
                                        "{}{white_elo}",
                                        if game.white.trim().is_empty() {
                                            "?"
                                        } else {
                                            game.white.trim()
                                        }
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(theme::scaled_font(theme::FONT_SM)))
                            .font_weight(theme::WEIGHT_SEMIBOLD)
                            .text_color(theme::text_bright())
                            .child(result_display(&game.result)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .size(px(12.))
                            .rounded(px(2.))
                            .border_1()
                            .border_color(theme::border())
                            .bg(gpui::rgb(theme::DARK_9)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(theme::scaled_font(theme::FONT_SM)))
                            .font_weight(theme::WEIGHT_SEMIBOLD)
                            .text_color(theme::text_bright())
                            .child(format!(
                                "{}{black_elo}",
                                if game.black.trim().is_empty() {
                                    "?"
                                } else {
                                    game.black.trim()
                                }
                            )),
                    ),
            )
            .child(
                div()
                    .text_size(px(theme::scaled_font(theme::FONT_XS)))
                    .text_color(theme::dimmed())
                    .child(details.join(" · ")),
            )
    }
}

fn sort_tournament_games(
    games: &mut [NormalizedGame],
    sort: TournamentSortField,
    direction: &SortDirection,
) {
    games.sort_by(|a, b| {
        let ordering = match sort {
            TournamentSortField::Date => match (&a.date, &b.date) {
                (Some(left), Some(right)) => left.cmp(right),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a.id.cmp(&b.id),
            },
            TournamentSortField::PlyCount => a
                .ply_count
                .unwrap_or_default()
                .cmp(&b.ply_count.unwrap_or_default()),
        }
        .then_with(|| a.id.cmp(&b.id));
        match direction {
            SortDirection::Asc => ordering,
            SortDirection::Desc => ordering.reverse(),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::panel_explorer::panel_explorer_error_text;
    use super::panel_local::build_local_panel_query;
    use super::panel_state::{PANEL_OPTIONS_FILE, PANEL_OPTIONS_VERSION};
    use super::panel_stats::{
        OpeningRow, format_count, format_opening_percentage, format_result_label,
        opening_percentage, result_bar_fractions, result_percentages,
    };
    use super::*;
    use crate::bind_keys;
    use crate::catalog::test_support::{MockReply, TestHttp};
    use crate::player_card::PlayerCardSource;
    use async_trait::async_trait;
    use chrono::NaiveDate;
    use ec_accounts::{
        ExplorerEndpoint, ExplorerError, HttpError, HttpRequest, HttpResponse, LichessGameSpeed,
        LichessRating, PlayerColor,
    };
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use std::path::Path;
    use std::time::Instant;

    struct FideHttp;

    #[async_trait]
    impl ec_accounts::HttpClient for FideHttp {
        async fn send(
            &self,
            _request: HttpRequest,
            _cancel: &ec_accounts::CancelToken,
        ) -> Result<HttpResponse, HttpError> {
            Ok(HttpResponse {
                status: 200,
                status_text: "OK".into(),
                url: "https://lichess.org/api/fide/player".into(),
                headers: Default::default(),
                body: br#"[{"id":123,"name":"Carlsen","federation":"NOR","title":"GM","year":1990,"standard":2837,"rapid":2818,"blitz":2854}]"#.to_vec(),
            })
        }
    }

    struct FideOffline;

    #[async_trait]
    impl ec_accounts::HttpClient for FideOffline {
        async fn send(
            &self,
            _request: HttpRequest,
            _cancel: &ec_accounts::CancelToken,
        ) -> Result<HttpResponse, HttpError> {
            Err(HttpError::Transport("fide lookup disabled in tests".into()))
        }
    }

    const FIXTURE_PGN: &str = r#"[Event "Alpha"]
[Site "Lisboa"]
[White "Carlsen"]
[Black "Kasparov"]
[Date "2026.01.10"]
[WhiteElo "2800"]
[BlackElo "2851"]
[Result "1-0"]

1. e4 e5 1-0

[Event "Alpha"]
[Site "https://lichess.org/abcdefgh"]
[White "Nakamura"]
[Black "Carlsen"]
[Date "2026.02.10"]
[WhiteElo "3100"]
[BlackElo "2800"]
[Result "0-1"]

1. e4 e5 0-1

[Event "Beta"]
[Site "Chess.com"]
[White "Carlsen"]
[Black "Caruana"]
[Date "2026.03.10"]
[WhiteElo "2800"]
[BlackElo "2750"]
[Result "1/2-1/2"]

1. e4 e5 1/2-1/2
"#;

    fn write_fixture(dir: &Path) -> PathBuf {
        let path = dir.join("fixture.pgn");
        std::fs::write(&path, FIXTURE_PGN).unwrap();
        path
    }

    pub(super) fn open_workspace<'a>(
        cx: &'a mut TestAppContext,
        profile: &Path,
    ) -> (Entity<Workspace>, &'a mut VisualTestContext) {
        cx.update(bind_keys);
        cx.add_window_view(|window, cx| {
            let mut view = Workspace::new(cx);
            view.load_database_state_from_dir(profile.to_path_buf(), cx);
            view.fide_http = Arc::new(FideOffline);
            view.focus.focus(window, cx);
            view
        })
    }

    #[track_caller]
    pub(super) fn wait_until(
        cx: &mut VisualTestContext,
        workspace: &Entity<Workspace>,
        mut check: impl FnMut(&Workspace, &App) -> bool,
    ) {
        let caller = std::panic::Location::caller();
        let deadline = Instant::now() + Duration::from_secs(40);
        loop {
            cx.executor().advance_clock(Duration::from_millis(25));
            cx.run_until_parked();
            if workspace.read_with(cx, |view, app| check(view, app)) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for database state (line {})",
                caller.line()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[track_caller]
    pub(super) fn click_id(cx: &mut VisualTestContext, id: &'static str) {
        let Some(bounds) = cx.debug_bounds(id) else {
            panic!("missing debug bounds for {id}");
        };
        cx.simulate_click(bounds.center(), Default::default());
        cx.run_until_parked();
    }

    fn start_import_and_wait(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
        pgn: &Path,
        title: &str,
        description: &str,
    ) -> PathBuf {
        workspace.update(cx, |view, cx| {
            view.database_start_import_files(
                vec![pgn.to_path_buf()],
                title.to_string(),
                description.to_string(),
                cx,
            );
        });
        wait_until(cx, workspace, |view, _| {
            view.databases.job.is_none()
                && !view.databases.list_loading
                && view.databases.entries.iter().any(|entry| {
                    entry
                        .info
                        .as_ref()
                        .is_some_and(|info| !info.needs_conversion && info.title == title)
                })
        });
        workspace.read_with(cx, |view, _| {
            view.databases
                .entries
                .iter()
                .find(|entry| {
                    entry
                        .info
                        .as_ref()
                        .is_some_and(|info| !info.needs_conversion && info.title == title)
                })
                .unwrap()
                .path
                .clone()
        })
    }

    fn all_games_query() -> GameQuery {
        GameQuery {
            options: Some(QueryOptions {
                skip_count: true,
                page: None,
                page_size: None,
                sort: GameSort::Id,
                direction: SortDirection::Asc,
            }),
            ..Default::default()
        }
    }

    fn blocking_games(
        workspace: &Entity<Workspace>,
        cx: &VisualTestContext,
        path: &Path,
        query: GameQuery,
    ) -> Vec<NormalizedGame> {
        let service = workspace.read_with(cx, |view, _| Arc::clone(&view.databases.service));
        service
            .runtime
            .block_on(service.db.get_games(path.to_path_buf(), query))
            .unwrap()
            .data
    }

    fn blocking_info(
        workspace: &Entity<Workspace>,
        cx: &VisualTestContext,
        path: &Path,
    ) -> DatabaseInfo {
        let service = workspace.read_with(cx, |view, _| Arc::clone(&view.databases.service));
        service
            .runtime
            .block_on(service.db.get_db_info(path.to_path_buf()))
            .unwrap()
    }

    fn set_game_field(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
        which: &str,
        value: &str,
    ) {
        workspace.update(cx, |view, cx| {
            let field = match which {
                "player1" => &view.databases.game_filter_fields.player1,
                "player2" => &view.databases.game_filter_fields.player2,
                "elo1_min" => &view.databases.game_filter_fields.elo1_min,
                "elo1_max" => &view.databases.game_filter_fields.elo1_max,
                "elo2_min" => &view.databases.game_filter_fields.elo2_min,
                "elo2_max" => &view.databases.game_filter_fields.elo2_max,
                "event" => &view.databases.game_filter_fields.event,
                "from" => &view.databases.game_filter_fields.from,
                "to" => &view.databases.game_filter_fields.to,
                _ => panic!("unknown field"),
            };
            field.update(cx, |field, cx| field.set_text(value.to_string(), cx));
            view.database_apply_filters(cx);
        });
    }

    #[gpui::test]
    fn database_player_profile_tabs_openings_and_fide_dialog(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let (workspace, cx) = open_workspace(cx, profile.path());
        let db_path = start_import_and_wait(&workspace, cx, &pgn, "Profile DB", "");
        workspace.update(cx, |view, cx| {
            view.fide_http = Arc::new(FideHttp);
            view.database_open_view(db_path.clone(), cx)
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        click_id(cx, "db-tab-players");
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                view.tab == DbTab::Players && !view.players_loading && !view.players.is_empty()
            })
        });
        click_id(cx, "db-player-row-0");
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                view.player_info
                    .as_ref()
                    .is_some_and(|info| !info.site_stats_data.is_empty())
                    && !view.player_info_loading
            }) && view
                .player_card_state(PlayerCardSource::Database)
                .fide_match
                .is_some()
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("db-player-card").is_some());
        assert!(cx.debug_bounds("db-player-fide-info").is_some());
        assert!(cx.debug_bounds("db-player-tab-overview").is_some());
        assert!(cx.debug_bounds("db-player-tab-ratings").is_some());
        assert!(cx.debug_bounds("db-player-tab-openings").is_some());
        workspace.read_with(cx, |view, _| {
            let state = view.player_card_state(PlayerCardSource::Database);
            let fide = state.fide_match.as_ref().unwrap();
            assert_eq!(fide.name, "Carlsen");
            assert_eq!(fide.title.as_deref(), Some("GM"));
            assert_eq!(fide.year, Some(1990));
        });

        // Shared FIDE info dialog opens via the header button.
        click_id(cx, "db-player-fide-info");
        wait_until(cx, &workspace, |view, _| {
            matches!(
                view.player_card_state(PlayerCardSource::Database)
                    .fide_dialog
                    .as_ref()
                    .map(|dialog| &dialog.lookup),
                Some(crate::fide::FideLookup::Loaded(_))
            )
        });
        assert!(cx.debug_bounds("fide-dialog").is_some());
        assert!(cx.debug_bounds("fide-loaded").is_some());
        click_id(cx, "fide-close");
        assert!(cx.debug_bounds("fide-dialog").is_none());

        // Ratings tab date-range and time-control controls update state.
        click_id(cx, "db-player-tab-ratings");
        assert!(cx.debug_bounds("db-player-date-30d").is_some());
        click_id(cx, "db-player-date-30d");
        click_id(cx, "db-player-ratings-tc-blitz");
        workspace.read_with(cx, |view, _| {
            let state = view.player_card_state(PlayerCardSource::Database);
            assert_eq!(state.tab, crate::player_card::PlayerTab::Ratings);
            assert_eq!(
                state.date_range,
                crate::player_card::RatingDateRange::Days30
            );
            assert_eq!(state.ratings_time_control, "blitz");
        });

        // Openings tab opens an analysis tab with the Database panel filtered
        // to the player's Black games.
        click_id(cx, "db-player-tab-openings");
        click_id(cx, "db-player-openings-color-black");
        click_id(cx, "db-player-open-in-analysis");
        workspace.read_with(cx, |view, cx| {
            assert_eq!(view.page, Page::Board);
            assert_eq!(view.panel_tab, PanelTab::Database);
            assert_eq!(view.databases.panel.source, DbPanelSource::Local);
            assert_eq!(view.databases.panel.local.player2, "Carlsen");
            assert_eq!(view.databases.panel.local.player1, "");
            assert!(
                view.documents[view.game]
                    .read(cx)
                    .title(cx)
                    .contains("Black Database")
            );
            assert!(view.databases.reference.as_ref() == Some(&db_path));
        });
    }

    #[gpui::test]
    fn database_position_filter_piece_editor_and_scoutfish_modal(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let (workspace, cx) = open_workspace(cx, profile.path());
        let db_path = start_import_and_wait(&workspace, cx, &pgn, "Filter DB", "");
        workspace.update(cx, |view, cx| view.database_open_view(db_path.clone(), cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        // Filters start collapsed to leave room for the game table.
        assert!(cx.debug_bounds("db-filters-toggle").is_some());
        assert!(cx.debug_bounds("db-games-filters-body").is_none());
        assert!(cx.debug_bounds("db-filter-sides").is_none());
        click_id(cx, "db-filters-toggle");
        assert!(cx.debug_bounds("db-games-filters-body").is_some());
        assert!(cx.debug_bounds("db-filter-sides").is_some());

        // Invalid FEN is rejected with an error and leaves the filter clear.
        workspace.update(cx, |view, cx| {
            view.databases
                .game_filter_fields
                .position
                .update(cx, |field, cx| {
                    field.set_text("not a fen".into(), cx);
                });
        });
        cx.run_until_parked();
        click_id(cx, "db-apply-filters");
        workspace.read_with(cx, |view, _| {
            assert!(view.databases.filter_position.is_none());
            assert!(
                view.databases
                    .view
                    .as_ref()
                    .unwrap()
                    .games_error
                    .contains("Invalid FEN")
            );
        });

        // The piece editor writes a FEN into the field and applying stores an
        // exact position query.
        click_id(cx, "db-position-editor-toggle");
        assert!(cx.debug_bounds("db-position-editor").is_some());
        click_id(cx, "db-position-empty");
        workspace.read_with(cx, |view, app| {
            assert_eq!(
                view.databases.game_filter_fields.position.read(app).text(),
                "8/8/8/8/8/8/8/8"
            );
        });
        click_id(cx, "db-position-piece-K");
        click_id(cx, "db-position-square-60");
        click_id(cx, "db-position-piece-k");
        click_id(cx, "db-position-square-62");
        click_id(cx, "db-position-piece-Q");
        click_id(cx, "db-position-square-0");
        let edited_fen = workspace.read_with(cx, |view, app| {
            view.databases.game_filter_fields.position.read(app).text()
        });
        assert_eq!(edited_fen, "Q7/8/8/8/8/8/8/4K1k1 w - - 0 1");
        click_id(cx, "db-apply-filters");
        workspace.read_with(cx, |view, app| {
            assert_eq!(
                view.databases.filter_position,
                Some(PositionFilter::Fen("Q7/8/8/8/8/8/8/4K1k1 w - - 0 1".into()))
            );
            let query = view.database_game_query(app).unwrap();
            let position = query.position.unwrap();
            assert_eq!(position.type_, "exact");
            assert_eq!(position.fen, "Q7/8/8/8/8/8/8/4K1k1 w - - 0 1");
        });
        // The DB query itself may fail without the AIX extension, but the
        // filter state and the query sent are correct.
        assert!(cx.debug_bounds("db-clear-position").is_some());
        click_id(cx, "db-clear-position");
        workspace.read_with(cx, |view, app| {
            assert!(view.databases.filter_position.is_none());
            assert!(
                view.databases
                    .game_filter_fields
                    .position
                    .read(app)
                    .text()
                    .is_empty()
            );
        });

        // Scoutfish Advanced Search modal builds and applies a JSON query.
        click_id(cx, "db-advanced-search");
        assert!(cx.debug_bounds("scoutfish-modal").is_some());
        assert!(cx.debug_bounds("scoutfish-mode-simple").is_some());
        assert!(cx.debug_bounds("scoutfish-json").is_none());
        click_id(cx, "scoutfish-rule-type-0-0");
        click_id(cx, "scoutfish-type-option-0-0-stm");
        click_id(cx, "scoutfish-stm-0-0-white");
        click_id(cx, "scoutfish-toggle-json");
        assert!(cx.debug_bounds("scoutfish-json").is_some());
        click_id(cx, "scoutfish-apply");
        assert!(cx.debug_bounds("scoutfish-modal").is_none());
        workspace.read_with(cx, |view, app| {
            assert_eq!(
                view.databases.filter_position,
                Some(PositionFilter::Scoutfish(r#"{"stm":"white"}"#.into()))
            );
            let query = view.database_game_query(app).unwrap();
            let position = query.position.unwrap();
            assert_eq!(position.type_, "scoutfish");
            assert_eq!(position.fen, r#"{"stm":"white"}"#);
        });
        assert!(cx.debug_bounds("db-scoutfish-active").is_some());
        assert!(cx.debug_bounds("db-clear-position").is_some());

        // Sequence mode adds steps, duplicates block applying, and sub-FEN
        // board editing writes the placement.
        click_id(cx, "db-scoutfish-active");
        click_id(cx, "scoutfish-mode-sequence");
        assert!(cx.debug_bounds("scoutfish-add-step").is_some());
        click_id(cx, "scoutfish-add-step");
        assert!(cx.debug_bounds("scoutfish-condition-1").is_some());
        // Second step: change its material rule to sub-fen and edit the board.
        click_id(cx, "scoutfish-rule-type-1-0");
        click_id(cx, "scoutfish-type-option-1-0-sub-fen");
        click_id(cx, "scoutfish-board-toggle-1-0");
        assert!(cx.debug_bounds("scoutfish-subfen-square-0").is_some());
        click_id(cx, "scoutfish-subfen-piece-K");
        click_id(cx, "scoutfish-subfen-square-0");
        workspace.read_with(cx, |view, _| {
            let modal = view.databases.scoutfish.as_ref().unwrap();
            let rule = &modal.state.conditions[1].rules[0];
            assert_eq!(rule.rule_type, ConditionRuleType::SubFen);
            assert_eq!(rule.values[0], "K7/8/8/8/8/8/8/8 w - - 0 1");
        });
        click_id(cx, "scoutfish-apply");
        workspace.read_with(cx, |view, _| match &view.databases.filter_position {
            Some(PositionFilter::Scoutfish(json)) => {
                let value: serde_json::Value = serde_json::from_str(json).unwrap();
                assert_eq!(
                    value,
                    serde_json::json!({"sequence": [{"sub-fen": "K7/8/8/8/8/8/8/8 w - - 0 1"}]})
                );
            }
            other => panic!("unexpected filter: {other:?}"),
        });

        // Clear filters removes the position filter and resets the editor.
        click_id(cx, "db-clear-filters");
        workspace.read_with(cx, |view, app| {
            assert!(view.databases.filter_position.is_none());
            assert!(
                view.databases
                    .game_filter_fields
                    .position
                    .read(app)
                    .text()
                    .is_empty()
            );
            assert!(!view.databases.position_editor.open);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
    }

    #[gpui::test]
    fn database_games_filters_collapse_persists_per_view(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let (workspace, cx) = open_workspace(cx, profile.path());
        let db_path = start_import_and_wait(&workspace, cx, &pgn, "Collapse DB", "");
        workspace.update(cx, |view, cx| view.database_open_view(db_path.clone(), cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        let collapsed_height = cx.debug_bounds("db-games-filters").unwrap().size.height;
        assert!(cx.debug_bounds("db-games-filters-body").is_none());
        workspace.read_with(cx, |view, _| {
            assert!(!view.databases.view.as_ref().unwrap().filters_open);
        });

        // Expanding gives the filter body and makes the card taller.
        click_id(cx, "db-filters-toggle");
        let expanded_height = cx.debug_bounds("db-games-filters").unwrap().size.height;
        assert!(
            expanded_height > collapsed_height,
            "expanded {expanded_height:?} vs collapsed {collapsed_height:?}"
        );
        assert!(cx.debug_bounds("db-games-filters-body").is_some());
        workspace.read_with(cx, |view, _| {
            assert!(view.databases.view.as_ref().unwrap().filters_open);
        });

        // Switching database tabs and back preserves the open state.
        click_id(cx, "db-tab-players");
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                view.tab == DbTab::Players && !view.players_loading && !view.players.is_empty()
            })
        });
        click_id(cx, "db-tab-games");
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                view.tab == DbTab::Games && !view.games_loading && view.games.len() == 3
            })
        });
        assert!(cx.debug_bounds("db-games-filters-body").is_some());

        // Collapse and reopen the database view: the closed state persists.
        click_id(cx, "db-filters-toggle");
        assert!(cx.debug_bounds("db-games-filters-body").is_none());
        workspace.update(cx, |view, cx| view.database_back_to_list(cx));
        cx.run_until_parked();
        workspace.update(cx, |view, cx| view.database_open_view(db_path.clone(), cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        assert!(cx.debug_bounds("db-games-filters-body").is_none());
        workspace.update(cx, |view, cx| view.database_toggle_filters(cx));
        workspace.update(cx, |view, cx| view.database_back_to_list(cx));
        cx.run_until_parked();
        workspace.update(cx, |view, cx| view.database_open_view(db_path, cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        assert!(cx.debug_bounds("db-games-filters-body").is_some());
        workspace.read_with(cx, |view, _| {
            assert!(view.databases.state.filters_open.values().any(|open| *open));
        });
    }

    #[gpui::test]
    fn import_browse_sort_filter_open_edit_export_and_delete(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let (workspace, cx) = open_workspace(cx, profile.path());
        let db_path = start_import_and_wait(&workspace, cx, &pgn, "Imported DB", "Test database");
        assert!(db_path.starts_with(profile.path().join("databases")));
        let info = blocking_info(&workspace, cx, &db_path);
        assert_eq!(info.title, "Imported DB");
        assert_eq!(info.description, "Test database");
        assert_eq!(info.game_count, 3);
        assert_eq!(info.player_count, 4);
        assert_eq!(info.event_count, 2);
        assert!(info.storage_size > 0);

        // Open the database view and check default sort (date descending).
        workspace.update(cx, |view, cx| view.database_open_view(db_path.clone(), cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        let order = workspace.read_with(cx, |view, _| {
            view.databases
                .view
                .as_ref()
                .unwrap()
                .games
                .iter()
                .map(|game| (game.white.clone(), game.black.clone()))
                .collect::<Vec<_>>()
        });
        assert_eq!(order[0], ("Carlsen".into(), "Caruana".into()));
        assert_eq!(order[2], ("Carlsen".into(), "Kasparov".into()));

        // Sort by white Elo and toggle the direction.
        workspace.update(cx, |view, cx| {
            view.database_sort_games(GameSort::WhiteElo, cx)
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games[0].white == "Nakamura")
        });
        workspace.update(cx, |view, cx| {
            view.database_sort_games(GameSort::WhiteElo, cx)
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                !view.games_loading
                    && view.games_sort == GameSort::WhiteElo
                    && view.games_direction == SortDirection::Asc
            })
        });

        // Filters: player name, event + date range, Elo range and result cycle.
        set_game_field(&workspace, cx, "player1", "Carlsen");
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 2)
        });
        workspace.update(cx, |view, cx| {
            view.databases
                .game_filter_fields
                .player1
                .update(cx, |field, cx| field.set_text(String::new(), cx));
        });
        set_game_field(&workspace, cx, "event", "Alpha");
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 2)
        });
        set_game_field(&workspace, cx, "from", "2026-02-01");
        set_game_field(&workspace, cx, "to", "2026-02-28");
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 1)
        });
        let filtered = workspace.read_with(cx, |view, _| {
            view.databases.view.as_ref().unwrap().games[0].white.clone()
        });
        assert_eq!(filtered, "Nakamura");
        workspace.update(cx, |view, cx| {
            view.database_clear_filters(cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        set_game_field(&workspace, cx, "elo1_min", "3000");
        set_game_field(&workspace, cx, "elo1_max", "3200");
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 1)
        });
        workspace.update(cx, |view, cx| {
            view.database_clear_filters(cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        workspace.update(cx, |view, cx| view.database_cycle_outcome(cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 1)
        });
        workspace.update(cx, |view, cx| view.database_cycle_outcome(cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                !view.games_loading
                    && view.filter_outcome.as_deref() == Some("0-1")
                    && view.games.len() == 1
            })
        });
        workspace.update(cx, |view, cx| view.database_clear_filters(cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        set_game_field(&workspace, cx, "elo1_min", "500");
        set_game_field(&workspace, cx, "elo1_max", "100");
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                !view.games_loading && view.games_error.contains("Invalid ELO range")
            })
        });
        workspace.update(cx, |view, cx| view.database_clear_filters(cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });

        // Players tab and player detail.
        workspace.update(cx, |view, cx| {
            view.database_select_view_tab(DbTab::Players, cx)
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.players_loading && view.players.len() == 4)
        });
        workspace.update(cx, |view, cx| view.database_select_player(0, cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                !view.player_info_loading
                    && view.player_info.is_some()
                    && view.selected_player_name.as_deref() == view.players[0].name.as_deref()
            })
        });

        // Tournaments tab and tournament game list.
        workspace.update(cx, |view, cx| {
            view.database_select_view_tab(DbTab::Tournaments, cx)
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.tournaments_loading && view.tournaments.len() == 2)
        });
        workspace.update(cx, |view, cx| view.database_select_tournament(0, cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                !view.tournament_games_loading && !view.tournament_games.is_empty()
            })
        });

        // Back to games for collection selection and export.
        workspace.update(cx, |view, cx| {
            view.database_select_view_tab(DbTab::Games, cx)
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        let first_id = workspace.read_with(cx, |view, _| {
            view.databases
                .view
                .as_ref()
                .unwrap()
                .games
                .iter()
                .find(|game| game.event == "Beta")
                .unwrap()
                .id
        });
        workspace.update(cx, |view, cx| {
            view.database_toggle_game_selected(first_id, cx)
        });
        let export_dir = tempfile::tempdir().unwrap();
        let collection_path = export_dir.path().join("collection.pgn");
        workspace.update(cx, |view, cx| {
            view.export_collection_to_pgn(
                db_path.clone(),
                vec![first_id],
                collection_path.clone(),
                cx,
            )
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while !collection_path.exists() && Instant::now() < deadline {
            cx.executor().advance_clock(Duration::from_millis(25));
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(collection_path.exists());
        let exported_collection = std::fs::read_to_string(&collection_path).unwrap();
        assert!(exported_collection.contains("[Event \"Beta\"]"));
        assert!(exported_collection.contains("1. e4 e5"));
        workspace.update(cx, |view, cx| {
            view.databases.error.clear();
            view.export_collection_to_pgn(
                db_path.clone(),
                vec![first_id],
                collection_path.clone(),
                cx,
            );
        });
        the_error_contains(&workspace, cx, "not overwritten");

        // Open a game into an analysis tab, edit it and save back to DuckDB.
        let target_index = workspace.read_with(cx, |view, _| {
            view.databases
                .view
                .as_ref()
                .unwrap()
                .games
                .iter()
                .position(|game| game.white == "Carlsen" && game.black == "Kasparov")
                .unwrap()
        });
        workspace.update(cx, |view, cx| {
            view.database_open_game_index(target_index, cx)
        });
        wait_until(cx, &workspace, |view, app| {
            view.page == Page::Board
                && view.documents.len() == 2
                && view.documents.last().unwrap().read(app).database.is_some()
        });
        let game_id = workspace.read_with(cx, |view, cx| {
            let doc = view.documents[view.game].read(cx);
            assert!(!doc.database.is_none(), "database origin missing");
            doc.database.as_ref().unwrap().game_id
        });
        workspace.update(cx, |view, cx| {
            let doc = view.documents[view.game].clone();
            let mut tree = doc.read(cx).tree.clone();
            while let Some(&child) = tree.nodes()[tree.current()].children.first() {
                tree.select(child);
            }
            doc.update(cx, |doc, _| doc.tree = tree);
            view.play("Nf3", cx);
            view.save_document_to_database(cx);
        });
        wait_until(cx, &workspace, |view, cx| {
            let doc = view.documents[view.game].read(cx);
            !doc.saving && !doc.dirty()
        });
        let saved_games = blocking_games(&workspace, cx, &db_path, all_games_query());
        let saved = saved_games
            .iter()
            .find(|game| game.id == game_id)
            .expect("saved game");
        assert!(saved.moves.contains("Nf3"), "moves: {}", saved.moves);

        // Ctrl/Cmd+S on a database-origin tab routes through write_db_game
        // (the existing "Save to database" path) instead of Save As.
        workspace.update(cx, |view, cx| {
            let doc = view.documents[view.game].clone();
            doc.update(cx, |doc, _| {
                let mut tree = doc.tree.clone();
                while let Some(&child) = tree.nodes()[tree.current()].children.first() {
                    tree.select(child);
                }
                doc.tree = tree;
            });
            view.play("Nc6", cx);
        });
        cx.update(|window, cx| {
            workspace.update(cx, |view, cx| view.focus.focus(window, cx));
        });
        cx.simulate_keystrokes(shortcut!("s"));
        wait_until(cx, &workspace, |view, cx| {
            let doc = view.documents[view.game].read(cx);
            !doc.saving && !doc.dirty() && view.file_dialog.is_none()
        });
        let saved_games = blocking_games(&workspace, cx, &db_path, all_games_query());
        let saved = saved_games
            .iter()
            .find(|game| game.id == game_id)
            .expect("saved game");
        assert!(saved.moves.contains("Nc6"), "moves: {}", saved.moves);

        // Export the whole database to a new PGN file only.
        let database_export = export_dir.path().join("database.pgn");
        workspace.update(cx, |view, cx| {
            view.databases.message.clear();
            view.export_database_to_pgn(db_path.clone(), database_export.clone(), cx)
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.message.starts_with("Exported to")
        });
        assert!(database_export.exists());
        let exported = std::fs::read_to_string(&database_export).unwrap();
        assert_eq!(exported.matches("[Event ").count(), 3);
        assert!(exported.contains("Nf3"));

        // Edit database info.
        workspace.update(cx, |view, cx| {
            view.databases.selected = Some(db_path.clone());
            view.database_select_entry(db_path.clone(), cx);
            view.databases
                .edit_title
                .update(cx, |field, cx| field.set_text("Renamed DB".into(), cx));
            view.databases.edit_description.update(cx, |field, cx| {
                field.set_text("Edited description".into(), cx)
            });
            view.database_save_info(cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.entries.iter().any(|entry| {
                entry.path == db_path
                    && entry
                        .info
                        .as_ref()
                        .is_some_and(|info| info.title == "Renamed DB")
            })
        });
        let renamed = blocking_info(&workspace, cx, &db_path);
        assert_eq!(renamed.description, "Edited description");

        // Compact (the open database tab no longer pins the file).
        workspace.update(cx, |view, cx| {
            let doc = view.documents[view.game].clone();
            doc.update(cx, |doc, _| doc.database = None);
            view.databases.message.clear();
            view.database_compact(db_path.clone(), cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.message == "Database compacted"
        });
        assert_eq!(blocking_info(&workspace, cx, &db_path).game_count, 3);

        // Delete confirmation: cancel keeps the file, confirm removes it.
        workspace.update(cx, |view, cx| {
            view.database_request_delete(db_path.clone(), cx)
        });
        assert!(workspace.read_with(cx, |view, _| view.databases.delete_confirm.is_some()));
        workspace.update(cx, |view, cx| view.database_cancel_delete(cx));
        assert!(db_path.exists());
        workspace.update(cx, |view, cx| {
            view.database_request_delete(db_path.clone(), cx);
            view.database_confirm_delete(cx);
        });
        wait_until(cx, &workspace, |view, _| {
            !db_path.exists()
                && !view.databases.list_loading
                && !view
                    .databases
                    .entries
                    .iter()
                    .any(|entry| entry.path == db_path)
        });
    }

    fn the_error_contains(workspace: &Entity<Workspace>, cx: &VisualTestContext, needle: &str) {
        let error = workspace.read_with(cx, |view, _| view.databases.error.clone());
        assert!(error.contains(needle), "error was: {error}");
    }

    #[gpui::test]
    fn database_origin_auto_save_writes_through_write_db_game(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let (workspace, cx) = open_workspace(cx, profile.path());
        let db_path = start_import_and_wait(&workspace, cx, &pgn, "Auto-save DB", "");
        workspace.update(cx, |view, cx| view.database_open_view(db_path.clone(), cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        let target_index = workspace.read_with(cx, |view, _| {
            view.databases
                .view
                .as_ref()
                .unwrap()
                .games
                .iter()
                .position(|game| game.white == "Carlsen" && game.black == "Kasparov")
                .unwrap()
        });
        workspace.update(cx, |view, cx| {
            view.database_open_game_index(target_index, cx)
        });
        wait_until(cx, &workspace, |view, app| {
            view.page == Page::Board
                && view.documents.len() == 2
                && view.documents.last().unwrap().read(app).database.is_some()
        });
        assert!(workspace.read_with(cx, |view, _| view.preferences.auto_save));
        let game_id = workspace.read_with(cx, |view, cx| {
            view.documents[view.game]
                .read(cx)
                .database
                .as_ref()
                .unwrap()
                .game_id
        });
        workspace.update(cx, |view, cx| {
            let doc = view.documents[view.game].clone();
            let mut tree = doc.read(cx).tree.clone();
            while let Some(&child) = tree.nodes()[tree.current()].children.first() {
                tree.select(child);
            }
            doc.update(cx, |doc, _| doc.tree = tree);
            view.play("Nf3", cx);
        });
        // No Ctrl/Cmd+S: the debounce writes the edited game to DuckDB.
        wait_until(cx, &workspace, |view, cx| {
            let doc = view.documents[view.game].read(cx);
            !doc.saving
                && !doc.dirty()
                && doc.auto_save_paused.is_none()
                && view
                    .databases
                    .view
                    .as_ref()
                    .is_some_and(|view| !view.games_loading)
        });
        let saved_games = blocking_games(&workspace, cx, &db_path, all_games_query());
        let saved = saved_games
            .iter()
            .find(|game| game.id == game_id)
            .expect("saved game");
        assert!(saved.moves.contains("Nf3"), "moves: {}", saved.moves);
        assert!(cx.debug_bounds("auto-save-notice").is_none());
        assert!(cx.debug_bounds("file-dialog").is_none());
    }

    #[gpui::test]
    fn restored_database_tab_keeps_auto_saving_to_its_database(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let (workspace, cx) = open_workspace(cx, profile.path());
        let db_path = start_import_and_wait(&workspace, cx, &pgn, "Restart DB", "");
        let game = blocking_games(&workspace, cx, &db_path, all_games_query())
            .into_iter()
            .find(|game| game.white == "Carlsen" && game.black == "Kasparov")
            .unwrap();
        workspace.update(cx, |view, cx| {
            view.open_database_game(&db_path, &game, true, "Restart DB", cx);
            let tabs = view.session_snapshot(cx);
            crate::session_store::write_saved_tabs(profile.path(), &tabs).unwrap();
            view.databases.service.db.clear_all_caches();
        });

        let profile_dir = profile.path().to_path_buf();
        let (restarted, cx) = cx.add_window_view(|window, cx| {
            let view = Workspace::new_with_profile_dir(cx, profile_dir);
            view.focus.focus(window, cx);
            view
        });
        cx.run_until_parked();
        restarted.update(cx, |view, cx| {
            let doc = view.documents[view.game].clone();
            doc.update(cx, |doc, _| {
                while !doc.tree.nodes()[doc.tree.current()].children.is_empty() {
                    doc.tree.forward();
                }
            });
            view.play("Nf3", cx);
            assert!(view.dirty(view.game, cx));
        });
        wait_until(cx, &restarted, |view, cx| {
            let doc = view.documents[view.game].read(cx);
            !doc.saving && !doc.dirty()
        });
        let saved = blocking_games(&restarted, cx, &db_path, all_games_query())
            .into_iter()
            .find(|saved| saved.id == game.id)
            .unwrap();
        assert!(saved.moves.contains("Nf3"), "moves: {}", saved.moves);
    }

    #[gpui::test]
    fn cancel_import_mid_way_and_reopen(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn_path = scratch.path().join("many.pgn");
        let mut pgn = String::new();
        for _ in 0..10_050 {
            pgn.push_str("[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n\n1. e4 *\n\n");
        }
        std::fs::write(&pgn_path, pgn).unwrap();
        let (workspace, cx) = open_workspace(cx, profile.path());
        workspace.update(cx, |view, cx| {
            view.databases.cancel_after_games = Some(10_000);
            view.database_start_import_files(
                vec![pgn_path],
                "Cancelled DB".into(),
                String::new(),
                cx,
            );
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.job.is_none()
                && !view.databases.list_loading
                && view.databases.entries.iter().any(|entry| {
                    entry.info.as_ref().is_some_and(|info| {
                        info.title == "Cancelled DB" && info.game_count == 10_000
                    })
                })
        });
        let db_path = workspace.read_with(cx, |view, _| {
            view.databases
                .entries
                .iter()
                .find(|entry| {
                    entry
                        .info
                        .as_ref()
                        .is_some_and(|info| info.title == "Cancelled DB")
                })
                .unwrap()
                .path
                .clone()
        });
        assert!(db_path.exists());
        workspace.update(cx, |view, cx| view.database_open_view(db_path.clone(), cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                !view.games_loading && view.games_count == Some(10_000) && view.games.len() == 25
            })
        });
    }

    fn create_legacy_sqlite(path: &Path) {
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch(
            "CREATE TABLE Info (Name TEXT, Value TEXT);
             INSERT INTO Info VALUES ('Title', 'Legacy title'), ('Description', 'Old games');
             CREATE TABLE Players (ID INTEGER, Name TEXT);
             INSERT INTO Players VALUES (1, 'White'), (2, 'Black');
             CREATE TABLE Events (ID INTEGER, Name TEXT);
             INSERT INTO Events VALUES (1, 'Test');
             CREATE TABLE Sites (ID INTEGER, Name TEXT);
             INSERT INTO Sites VALUES (1, 'Lisboa');
             CREATE TABLE Games (ID INTEGER, EventID INTEGER, SiteID INTEGER, Date TEXT,
                UTCTime TEXT, Round INTEGER, WhiteID INTEGER, BlackID INTEGER, WhiteElo INTEGER,
                BlackElo INTEGER, Result TEXT, TimeControl TEXT, ECO TEXT, FEN TEXT, Moves BLOB);
             INSERT INTO Games VALUES (42, 1, 1, '2020.??.??', '12:34:56', 3, 1, 2,
                2400, 2300, '1-0', '300+3', 'C20', NULL, X'0C');",
        )
        .unwrap();
    }

    #[gpui::test]
    fn legacy_conversion_works_on_a_copy(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let original = scratch.path().join("original.db3");
        let copy = scratch.path().join("copy.db3");
        create_legacy_sqlite(&original);
        std::fs::copy(&original, &copy).unwrap();
        let original_bytes = std::fs::read(&original).unwrap();
        let copy_bytes = std::fs::read(&copy).unwrap();
        let (workspace, cx) = open_workspace(cx, profile.path());
        workspace.update(cx, |view, cx| view.database_add_existing(copy.clone(), cx));
        wait_until(cx, &workspace, |view, _| {
            !view.databases.list_loading
                && view.databases.entries.iter().any(|entry| {
                    entry.path == copy && entry.is_legacy() && entry.title() == "Legacy title"
                })
        });
        workspace.update(cx, |view, cx| {
            view.database_select_entry(copy.clone(), cx);
            view.databases.error.clear();
            view.database_save_info(cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.error.contains("read-only")
        });
        assert_eq!(std::fs::read(&original).unwrap(), original_bytes);
        assert_eq!(std::fs::read(&copy).unwrap(), copy_bytes);

        workspace.update(cx, |view, cx| {
            view.database_convert_legacy(copy.clone(), cx)
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.job.is_none()
                && !view.databases.list_loading
                && view.databases.entries.iter().any(|entry| {
                    entry.managed
                        && entry.path != copy
                        && entry
                            .info
                            .as_ref()
                            .is_some_and(|info| !info.needs_conversion && info.game_count == 1)
                })
        });
        let converted = workspace.read_with(cx, |view, _| {
            view.databases
                .entries
                .iter()
                .find(|entry| entry.managed && entry.path != copy)
                .unwrap()
                .path
                .clone()
        });
        assert!(converted.starts_with(profile.path().join("databases")));
        assert_eq!(std::fs::read(&original).unwrap(), original_bytes);
        assert_eq!(std::fs::read(&copy).unwrap(), copy_bytes);
        let games = blocking_games(&workspace, cx, &converted, all_games_query());
        assert_eq!(games.len(), 1);
        assert!(games[0].moves.contains("e4"));
    }

    #[gpui::test]
    fn external_database_stays_read_only(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let external = scratch.path().join("external.duckdb");
        let service = ec_db::DbService::default();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        runtime
            .block_on(service.convert_pgn(
                vec![pgn],
                external.clone(),
                None,
                "External DB".into(),
                Some("Shared library".into()),
                Arc::new(ec_db::NoopProgressSink),
                CancelToken::new(),
            ))
            .unwrap();
        drop(runtime);
        // Windows locks the file while the service has it open.
        drop(service);
        let before = std::fs::read(&external).unwrap();
        let (workspace, cx) = open_workspace(cx, profile.path());
        workspace.update(cx, |view, cx| {
            view.database_add_existing(external.clone(), cx)
        });
        wait_until(cx, &workspace, |view, _| {
            !view.databases.list_loading
                && view
                    .databases
                    .entries
                    .iter()
                    .any(|entry| entry.path == external && entry.ready().is_some())
        });
        assert!(workspace.read_with(cx, |view, _| {
            !view
                .databases
                .entries
                .iter()
                .find(|entry| entry.path == external)
                .unwrap()
                .managed
        }));
        workspace.update(cx, |view, cx| {
            view.database_select_entry(external.clone(), cx);
            view.databases
                .edit_title
                .update(cx, |field, cx| field.set_text("Changed".into(), cx));
            view.databases.error.clear();
            view.database_save_info(cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.error.contains("read-only")
        });
        workspace.update(cx, |view, cx| {
            view.databases.error.clear();
            view.database_request_delete(external.clone(), cx);
        });
        assert!(workspace.read_with(cx, |view, _| view.databases.delete_confirm.is_none()));
        assert!(workspace.read_with(cx, |view, _| { view.databases.error.contains("read-only") }));
        workspace.update(cx, |view, cx| view.database_open_view(external.clone(), cx));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        workspace.update(cx, |view, cx| {
            view.database_open_game_index(0, cx);
            view.play("Nf3", cx);
            view.save_document_to_database(cx);
        });
        assert!(workspace.read_with(cx, |view, _| { view.message.contains("read-only") }));
        let export_path = scratch.path().join("external-export.pgn");
        workspace.update(cx, |view, cx| {
            view.export_database_to_pgn(external.clone(), export_path.clone(), cx)
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while !export_path.exists() && Instant::now() < deadline {
            cx.executor().advance_clock(Duration::from_millis(25));
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(export_path.exists());
        // Below the UI checks, DuckDB itself holds the file read-only.
        let db = workspace.read_with(cx, |view, _| view.databases.service.db.clone());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(
            runtime
                .block_on(db.edit_db_info(external.clone(), Some("Bypass".into()), None))
                .is_err()
        );
        db.clear_all_caches();
        assert_eq!(std::fs::read(&external).unwrap(), before);
    }

    #[test]
    fn service_level_ec_db_import_query_export() {
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let db_path = scratch.path().join("service.duckdb");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let service = ec_db::DbService::default();
        runtime.block_on(async {
            service
                .convert_pgn(
                    vec![pgn],
                    db_path.clone(),
                    None,
                    "Service DB".into(),
                    Some("Round trip".into()),
                    Arc::new(ec_db::NoopProgressSink),
                    CancelToken::new(),
                )
                .await
                .unwrap();
            let info = service.get_db_info(db_path.clone()).await.unwrap();
            assert_eq!(info.game_count, 3);
            assert_eq!(info.player_count, 4);
            let query = GameQuery {
                options: Some(QueryOptions {
                    skip_count: false,
                    page: Some(1),
                    page_size: Some(2),
                    sort: GameSort::Date,
                    direction: SortDirection::Desc,
                }),
                sides: Some(Sides::WhiteBlack),
                player1: Some("Carlsen".into()),
                outcome: Some("1/2-1/2".into()),
                ..Default::default()
            };
            let response = service.get_games(db_path.clone(), query).await.unwrap();
            assert_eq!(response.count, Some(1));
            assert_eq!(response.data[0].black, "Caruana");
            let ids = service
                .collection_ids(db_path.clone(), all_games_query())
                .await
                .unwrap();
            assert_eq!(ids.len(), 3);
            let collection = scratch.path().join("service-collection.pgn");
            service
                .export_collection(db_path.clone(), vec![ids[0]], collection.clone())
                .await
                .unwrap();
            assert!(std::fs::read_to_string(&collection).unwrap().contains("e4"));
            let full = scratch.path().join("service-full.pgn");
            service
                .export_to_pgn(db_path.clone(), full.clone())
                .await
                .unwrap();
            assert_eq!(
                std::fs::read_to_string(&full)
                    .unwrap()
                    .matches("[Event ")
                    .count(),
                3
            );
        });
    }

    #[gpui::test]
    fn position_search_without_extension_shows_message(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let (workspace, cx) = open_workspace(cx, profile.path());
        let db_path = start_import_and_wait(&workspace, cx, &pgn, "Search DB", "");
        let has_extension =
            workspace.read_with(cx, |view, _| view.databases.service.extension.is_some());
        if has_extension {
            eprintln!("SKIP position_search_without_extension_shows_message: host can load AIX");
            return;
        }
        workspace.update(cx, |view, cx| {
            view.database_set_reference(Some(db_path), cx);
            if view.active_is_new_tab(cx) {
                view.convert_new_tab_to_analysis(None, cx);
            }
            view.page = Page::Board;
            view.panel_tab = PanelTab::Database;
            view.refresh(false, cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.panel.stats_error.is_some()
        });
        let error = workspace.read_with(cx, |view, _| {
            view.databases.panel.stats_error.clone().unwrap()
        });
        assert!(error.contains("AIX extension"), "{error}");
    }

    #[gpui::test]
    fn position_search_stats_and_games(cx: &mut TestAppContext) {
        let extension = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .map(|root| root.join("aixchess.duckdb_extension"))
            .unwrap();
        if let Err(error) = DatabaseService::probe(&extension) {
            eprintln!(
                "SKIP position_search_stats_and_games: AIX extension at {} cannot be loaded on this target ({error})",
                extension.display()
            );
            return;
        }
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let (workspace, cx) = open_workspace(cx, profile.path());
        let db_path = start_import_and_wait(&workspace, cx, &pgn, "Search DB", "");
        workspace.update(cx, |view, cx| {
            view.configure_database_extension(extension);
            view.database_set_reference(Some(db_path), cx);
            let doc = view.documents[view.game].clone();
            let mut tree = Tree::parse("1. e4 e5 *").unwrap();
            let child = tree.nodes()[0].children[0];
            tree.select(child);
            doc.update(cx, |doc, _| doc.tree = tree);
            view.page = Page::Board;
            view.panel_tab = PanelTab::Database;
            view.refresh(false, cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.panel.stats_done.is_some() && !view.databases.panel.loading_stats
        });
        let stats = workspace.read_with(cx, |view, _| view.databases.panel.stats.clone());
        assert!(!stats.is_empty(), "expected position stats");
        assert!(
            stats
                .iter()
                .any(|stat| stat.move_ == "e5" && stat.total >= 1)
        );
        workspace.update(cx, |view, cx| {
            view.database_panel_tab(DbPanelTab::Games, cx)
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.panel.games_done.is_some() && !view.databases.panel.loading_games
        });
        let count = workspace.read_with(cx, |view, _| view.databases.panel.games.len());
        assert!(count > 0);
        workspace.update(cx, |view, cx| view.database_panel_open_game(0, cx));
        wait_until(cx, &workspace, |view, app| {
            view.page == Page::Board
                && view
                    .documents
                    .last()
                    .is_some_and(|doc| doc.read(app).database.is_some())
        });
    }

    #[gpui::test]
    fn sidebar_page_tabs_keyboard_and_panel_open(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let (workspace, cx) = open_workspace(cx, profile.path());
        let db_path = start_import_and_wait(&workspace, cx, &pgn, "Listed DB", "");
        let sidebar = cx.debug_bounds("sidebar-databases").unwrap().center();
        cx.simulate_click(sidebar, Default::default());
        cx.run_until_parked();
        workspace.read_with(cx, |view, _| assert!(view.page == Page::Databases));
        assert!(cx.debug_bounds("databases-page").is_some());

        workspace.update(cx, |view, cx| {
            view.database_select_entry(db_path.clone(), cx);
        });
        cx.run_until_parked();
        let explore = cx.debug_bounds("db-explore").unwrap().center();
        cx.simulate_click(explore, Default::default());
        cx.run_until_parked();
        workspace.read_with(cx, |view, _| assert!(view.page == Page::DatabaseView));
        wait_until(cx, &workspace, |view, _| {
            view.databases
                .view
                .as_ref()
                .is_some_and(|view| !view.games_loading && view.games.len() == 3)
        });
        assert!(cx.debug_bounds("database-view-page").is_some());

        let players_tab = cx.debug_bounds("db-tab-players").unwrap().center();
        cx.simulate_click(players_tab, Default::default());
        cx.run_until_parked();
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                view.tab == DbTab::Players && !view.players_loading && view.players.len() == 4
            })
        });
        let tournaments_tab = cx.debug_bounds("db-tab-tournaments").unwrap().center();
        cx.simulate_click(tournaments_tab, Default::default());
        cx.run_until_parked();
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                view.tab == DbTab::Tournaments
                    && !view.tournaments_loading
                    && view.tournaments.len() == 2
            })
        });
        let games_tab = cx.debug_bounds("db-tab-games").unwrap().center();
        cx.simulate_click(games_tab, Default::default());
        cx.run_until_parked();
        wait_until(cx, &workspace, |view, _| {
            view.databases.view.as_ref().is_some_and(|view| {
                view.tab == DbTab::Games && !view.games_loading && view.games.len() == 3
            })
        });

        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        workspace.read_with(cx, |view, _| {
            assert_eq!(view.databases.view.as_ref().unwrap().selected_game, Some(0));
        });
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        workspace.read_with(cx, |view, _| {
            assert_eq!(view.databases.view.as_ref().unwrap().selected_game, Some(1));
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        workspace.read_with(cx, |view, cx| {
            assert!(view.page == Page::Board);
            assert_eq!(view.documents.len(), 2);
            assert!(view.documents.last().unwrap().read(cx).database.is_some());
        });
        let panel_tab = cx.debug_bounds("panel-tab-database").unwrap().center();
        cx.simulate_click(panel_tab, Default::default());
        cx.run_until_parked();
        workspace.read_with(cx, |view, _| {
            assert!(view.panel_tab == PanelTab::Database);
        });
        assert!(cx.debug_bounds("db-panel").is_some());
    }

    pub(super) fn setup_explorer_backend(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
        profile: &Path,
        http: Arc<TestHttp>,
        token: Option<&str>,
    ) {
        workspace.update(cx, |view, cx| {
            let credentials: Arc<dyn ec_accounts::CredentialStore> =
                Arc::new(ec_accounts::InMemoryCredentialStore::new());
            let db = view.databases.service.db.clone();
            view.set_accounts_test_backend(
                http.clone(),
                credentials.clone(),
                db,
                profile.to_path_buf(),
                cx,
            );
            if let Some(token) = token {
                credentials
                    .set_token(
                        ec_accounts::AccountProvider::Lichess,
                        "alice",
                        &ec_accounts::AccessToken::new(token),
                    )
                    .unwrap();
                view.accounts.sessions.push(ec_accounts::Session {
                    lichess: Some(ec_accounts::LichessSession {
                        username: "alice".into(),
                        account: ec_accounts::LichessAccount {
                            id: "alice".into(),
                            username: "alice".into(),
                            ..Default::default()
                        },
                        access_token: None,
                    }),
                    chess_com: None,
                    player: Some("Alice".into()),
                    updated_at: 0,
                });
            }
            view.configure_database_panel_http(http.clone(), NetworkPolicy::none());
        });
    }

    fn explorer_payload() -> serde_json::Value {
        serde_json::json!({
            "white": 100,
            "draws": 50,
            "black": 50,
            "moves": [
                {"uci": "e7e5", "san": "e5", "averageRating": 2500,
                 "white": 60, "draws": 30, "black": 10}
            ],
            "topGames": [
                {
                    "uci": "e7e5", "id": "abcd1234efgh", "winner": "white",
                    "speed": "blitz", "mode": "rated", "year": 2024, "month": "2024-03",
                    "white": {"name": "Alice", "rating": 2800},
                    "black": {"name": "Bob", "rating": 2500}
                },
                {
                    "uci": "e7e5", "id": "wxyz5678ijkl", "winner": null,
                    "speed": "rapid", "mode": "rated", "year": 2023, "month": "2023-11",
                    "white": {"name": "Carol", "rating": 2400},
                    "black": {"name": "Dave", "rating": 2450}
                }
            ]
        })
    }

    fn explorer_pgn_white() -> &'static str {
        "[Event \"Rated Blitz game\"]\n[Site \"https://lichess.org/abcd1234\"]\n[Date \"2024.03.15\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n[WhiteElo \"2800\"]\n[BlackElo \"2500\"]\n[TimeControl \"180+2\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n"
    }

    fn explorer_pgn_draw() -> &'static str {
        "[Event \"Rated Rapid game\"]\n[Site \"https://lichess.org/wxyz5678\"]\n[Date \"2023.11.02\"]\n[White \"Carol\"]\n[Black \"Dave\"]\n[Result \"1/2-1/2\"]\n[WhiteElo \"2400\"]\n[BlackElo \"2450\"]\n[TimeControl \"600+0\"]\n\n1. d4 d5 1/2-1/2\n"
    }

    pub(super) fn set_database_panel_tree(
        workspace: &Entity<Workspace>,
        cx: &mut VisualTestContext,
        pgn: &str,
    ) {
        workspace.update(cx, |view, cx| {
            if view.active_is_new_tab(cx) {
                view.convert_new_tab_to_analysis(None, cx);
            }
            let doc = view.documents[view.game].clone();
            let tree = Tree::parse(pgn).unwrap();
            doc.update(cx, |doc, _| doc.tree = tree);
            view.page = Page::Board;
            view.panel_tab = PanelTab::Database;
            view.refresh(false, cx);
        });
    }

    #[gpui::test]
    fn database_panel_options_persist_and_reload(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let (workspace, cx) = open_workspace(cx, profile.path());
        assert_eq!(
            workspace.read_with(cx, |view, _| view.databases.panel_options.clone()),
            StoredPanelOptions::default()
        );
        workspace.update(cx, |view, cx| {
            view.database_panel_toggle_speed(LichessGameSpeed::UltraBullet, cx);
            view.database_panel_toggle_speed(LichessGameSpeed::Bullet, cx);
            view.database_panel_toggle_rating(LichessRating::R0, cx);
            view.database_panel_set_color(PlayerColor::Black, cx);
            let fields = &view.databases.panel_fields;
            fields
                .lichess_since
                .update(cx, |field, cx| field.set_text("2024-03".into(), cx));
            fields
                .lichess_until
                .update(cx, |field, cx| field.set_text("2024-06".into(), cx));
            fields
                .lichess_player
                .update(cx, |field, cx| field.set_text("alice".into(), cx));
            fields
                .masters_since
                .update(cx, |field, cx| field.set_text("2020".into(), cx));
            fields
                .masters_until
                .update(cx, |field, cx| field.set_text("2023".into(), cx));
            view.database_panel_option_fields_changed(cx);
        });
        let saved = workspace.read_with(cx, |view, _| view.databases.panel_options.clone());
        assert!(saved.lichess.speeds.as_ref().is_some_and(|speeds| {
            speeds.contains(&LichessGameSpeed::UltraBullet)
                && !speeds.contains(&LichessGameSpeed::Bullet)
        }));
        assert!(
            saved
                .lichess
                .ratings
                .as_ref()
                .is_some_and(|ratings| ratings.contains(&LichessRating::R0))
        );
        assert_eq!(saved.lichess.color, Some(PlayerColor::Black));
        assert_eq!(saved.lichess.since, NaiveDate::from_ymd_opt(2024, 3, 1));
        assert_eq!(saved.lichess.until, NaiveDate::from_ymd_opt(2024, 6, 1));
        assert_eq!(saved.lichess.player.as_deref(), Some("alice"));
        assert_eq!(saved.masters.since, NaiveDate::from_ymd_opt(2020, 1, 1));
        assert_eq!(saved.masters.until, NaiveDate::from_ymd_opt(2023, 1, 1));
        let text = std::fs::read_to_string(profile.path().join(PANEL_OPTIONS_FILE)).unwrap();
        let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(stored["version"], PANEL_OPTIONS_VERSION);
        assert_eq!(stored["lichess"]["color"], "black");
        assert_eq!(stored["lichess"]["since"], "2024-03-01");
        assert_eq!(stored["lichess"]["player"], "alice");
        assert_eq!(stored["masters"]["since"], "2020-01-01");

        // Reloading the profile store restores both persisted option objects and fields.
        workspace.update(cx, |view, cx| {
            view.databases.panel_options = StoredPanelOptions::default();
            view.load_database_state_from_dir(profile.path().to_path_buf(), cx);
        });
        workspace.read_with(cx, |view, cx| {
            assert_eq!(view.databases.panel_options, saved);
            assert_eq!(
                view.databases.panel_fields.lichess_since.read(cx).text(),
                "2024-03"
            );
            assert_eq!(
                view.databases.panel_fields.lichess_until.read(cx).text(),
                "2024-06"
            );
            assert_eq!(
                view.databases.panel_fields.lichess_player.read(cx).text(),
                "alice"
            );
            assert_eq!(
                view.databases.panel_fields.masters_since.read(cx).text(),
                "2020"
            );
            assert_eq!(
                view.databases.panel_fields.masters_until.read(cx).text(),
                "2023"
            );
        });
    }

    #[gpui::test]
    fn database_panel_explorer_request_from_position_and_open_game(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let (workspace, cx) = open_workspace(cx, profile.path());
        let http = TestHttp::new(vec![
            MockReply::json(explorer_payload()),
            MockReply::text(explorer_pgn_white()),
            MockReply::text(explorer_pgn_draw()),
            MockReply::json(
                serde_json::json!({"white":0,"draws":0,"black":0,"moves":[],"topGames":[]}),
            ),
        ]);
        setup_explorer_backend(
            &workspace,
            cx,
            profile.path(),
            http.clone(),
            Some("secret-token"),
        );
        set_database_panel_tree(&workspace, cx, "1. e4 *");
        workspace.update(cx, |view, cx| {
            let doc = view.documents[view.game].clone();
            let mut tree = doc.read(cx).tree.clone();
            let child = tree.nodes()[0].children[0];
            tree.select(child);
            doc.update(cx, |doc, _| doc.tree = tree);
            view.refresh(false, cx);
            view.database_panel_toggle_speed(LichessGameSpeed::UltraBullet, cx);
            view.database_panel_toggle_rating(LichessRating::R0, cx);
            view.database_panel_set_color(PlayerColor::Black, cx);
            let fields = &view.databases.panel_fields;
            fields
                .lichess_since
                .update(cx, |field, cx| field.set_text("2024-03".into(), cx));
            fields
                .lichess_player
                .update(cx, |field, cx| field.set_text("alice".into(), cx));
            view.database_panel_option_fields_changed(cx);
            view.database_panel_set_source(DbPanelSource::LichessAll, cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.panel.explorer_done_key.is_some()
                && !view.databases.panel.explorer_loading
        });
        let requests = http.requests();
        assert_eq!(requests.len(), 3, "explorer + two exported PGNs");
        let url = &requests[0].url;
        assert!(
            url.starts_with("https://explorer.lichess.org/player?"),
            "{url}"
        );
        assert!(
            url.contains(
                "fen=rnbqkbnr%2Fpppppppp%2F8%2F8%2F4P3%2F8%2FPPPP1PPP%2FRNBQKBNR+b+KQkq+-+0+1"
            ),
            "{url}"
        );
        assert!(url.contains("player=alice"), "{url}");
        assert!(url.contains("color=black"), "{url}");
        assert!(url.contains("since=2024-03"), "{url}");
        assert!(
            url.contains(
                "speeds=bullet%2Cblitz%2Crapid%2Cclassical%2Ccorrespondence%2CultraBullet"
            ),
            "{url}"
        );
        assert!(
            url.contains("ratings=1000%2C1200%2C1400%2C1600%2C1800%2C2000%2C2200%2C2500%2C0"),
            "{url}"
        );
        assert_eq!(
            requests[0].headers.get("Authorization"),
            Some("Bearer secret-token")
        );
        assert_eq!(requests[1].url, "https://lichess.org/game/export/abcd1234");
        assert_eq!(requests[2].url, "https://lichess.org/game/export/wxyz5678");
        let (openings, games) = workspace.read_with(cx, |view, _| {
            (
                view.databases.panel.explorer_openings.clone(),
                view.databases.panel.explorer_games.clone(),
            )
        });
        assert_eq!(openings.len(), 1);
        assert_eq!(openings[0].move_, "e5");
        assert_eq!(openings[0].total, 100.0);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].white, "Alice");
        assert_eq!(games[0].black, "Bob");
        assert_eq!(games[0].white_elo, Some(2800));
        assert_eq!(games[0].black_elo, Some(2500));
        assert_eq!(games[0].result, Outcome::WhiteWin);
        assert_eq!(games[0].ply_count, Some(4));
        assert_eq!(games[0].date.as_deref(), Some("2024.03.15"));
        assert_eq!(games[0].id, 0);
        assert_eq!(games[1].result, Outcome::Draw);

        // Switching to Games reuses the fetched explorer response.
        workspace.update(cx, |view, cx| {
            view.database_panel_tab(DbPanelTab::Games, cx);
        });
        cx.run_until_parked();
        assert_eq!(
            http.request_count(),
            3,
            "no refetch for switching between Stats and Games"
        );
        workspace.update(cx, |view, cx| {
            view.database_panel_open_game(0, cx);
        });
        workspace.read_with(cx, |view, cx| {
            assert_eq!(view.documents.len(), 2);
            let doc = view.documents.last().unwrap().read(cx);
            assert_eq!(doc.custom_title.as_deref(), Some("Alice - Bob"));
            assert!(doc.tree.to_pgn().contains("1. e4 e5 2. Nf3 Nc6"));
        });
    }

    #[gpui::test]
    fn database_panel_opening_click_plays_move(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let (workspace, cx) = open_workspace(cx, profile.path());
        let mut payload = explorer_payload();
        payload["topGames"] = serde_json::json!([]);
        let http = TestHttp::new(vec![
            MockReply::json(payload.clone()),
            MockReply::json(payload),
        ]);
        setup_explorer_backend(&workspace, cx, profile.path(), http.clone(), Some("token"));
        set_database_panel_tree(&workspace, cx, "1. e4 *");
        workspace.update(cx, |view, cx| {
            let doc = view.documents[view.game].clone();
            let mut tree = doc.read(cx).tree.clone();
            select_mainline_end(&mut tree);
            doc.update(cx, |doc, _| doc.tree = tree);
            view.refresh(false, cx);
            view.database_panel_set_source(DbPanelSource::LichessAll, cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.panel.explorer_done_key.is_some()
                && !view.databases.panel.explorer_loading
        });
        cx.run_until_parked();
        let row = cx.debug_bounds("db-panel-opening-0").expect("opening row");
        cx.simulate_click(row.center(), Default::default());
        cx.run_until_parked();
        workspace.read_with(cx, |view, cx| {
            let tree = &view.documents[view.game].read(cx).tree;
            assert_eq!(tree.nodes()[tree.current()].san, "e5");
        });
    }

    #[gpui::test]
    fn database_panel_explorer_missing_token_network_disabled_and_rate_limit(
        cx: &mut TestAppContext,
    ) {
        // Missing Lichess token: warning state, never fetch.
        let profile = tempfile::tempdir().unwrap();
        let (workspace, cx) = open_workspace(cx, profile.path());
        let http = TestHttp::new(vec![]);
        setup_explorer_backend(&workspace, cx, profile.path(), http.clone(), None);
        set_database_panel_tree(&workspace, cx, "1. e4 *");
        workspace.update(cx, |view, cx| {
            view.database_panel_set_source(DbPanelSource::LichessAll, cx);
        });
        cx.run_until_parked();
        assert_eq!(http.request_count(), 0);
        workspace.read_with(cx, |view, _| {
            assert!(view.panel_explorer_token().is_none());
            assert!(view.databases.panel.explorer_error.is_none());
            assert!(!view.databases.panel.explorer_loading);
        });
        assert!(cx.debug_bounds("db-panel-auth-warning").is_some());

        // Network disabled by preference: no request, network-disabled error.
        let profile = tempfile::tempdir().unwrap();
        let (workspace, cx) = open_workspace(cx, profile.path());
        let http = TestHttp::new(vec![]);
        setup_explorer_backend(&workspace, cx, profile.path(), http.clone(), Some("token"));
        workspace.update(cx, |view, cx| view.set_database_network_enabled(false, cx));
        set_database_panel_tree(&workspace, cx, "1. e4 *");
        workspace.update(cx, |view, cx| {
            view.database_panel_set_source(DbPanelSource::LichessAll, cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.panel.explorer_done_key.is_some()
                && !view.databases.panel.explorer_loading
        });
        assert_eq!(http.request_count(), 0);
        let error = workspace.read_with(cx, |view, _| {
            view.databases
                .panel
                .explorer_error
                .clone()
                .unwrap_or_default()
        });
        assert!(error.contains("network disabled by policy"), "{error}");

        // Rate limit response: mapped error includes the retry hint.
        let profile = tempfile::tempdir().unwrap();
        let (workspace, cx) = open_workspace(cx, profile.path());
        let http = TestHttp::new(vec![
            MockReply::status(429).with_header("Retry-After", "12"),
        ]);
        setup_explorer_backend(&workspace, cx, profile.path(), http.clone(), Some("token"));
        set_database_panel_tree(&workspace, cx, "1. e4 *");
        workspace.update(cx, |view, cx| {
            view.database_panel_set_source(DbPanelSource::LichessAll, cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.panel.explorer_done_key.is_some()
                && !view.databases.panel.explorer_loading
        });
        assert_eq!(http.request_count(), 1);
        let error = workspace.read_with(cx, |view, _| {
            view.databases
                .panel
                .explorer_error
                .clone()
                .unwrap_or_default()
        });
        assert!(error.contains("rate limited"), "{error}");
        assert!(error.contains("retry after 12s"), "{error}");
    }

    #[gpui::test]
    fn database_panel_rapid_position_changes_debounce_and_drop_stale(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let (workspace, cx) = open_workspace(cx, profile.path());
        let mut payload = explorer_payload();
        payload["topGames"] = serde_json::json!([]);
        let http = TestHttp::new(vec![MockReply::json(payload)]);
        setup_explorer_backend(&workspace, cx, profile.path(), http.clone(), Some("token"));
        workspace.update(cx, |view, cx| {
            if view.active_is_new_tab(cx) {
                view.convert_new_tab_to_analysis(None, cx);
            }
            view.page = Page::Board;
            view.panel_tab = PanelTab::Database;
            let doc = view.documents[view.game].clone();
            let mut e4 = Tree::parse("1. e4 *").unwrap();
            select_mainline_end(&mut e4);
            doc.update(cx, |doc, _| {
                doc.database_source = DbPanelSource::LichessAll;
                doc.tree = e4;
            });
            view.refresh(false, cx);
            // Move again before the 50 ms debounce fires: the stale request
            // must be dropped and only the final position requested.
            let doc = view.documents[view.game].clone();
            let mut d4 = Tree::parse("1. d4 *").unwrap();
            select_mainline_end(&mut d4);
            doc.update(cx, |doc, _| {
                doc.tree = d4;
            });
            view.refresh(false, cx);
        });
        wait_until(cx, &workspace, |view, _| {
            view.databases.panel.explorer_done_key.is_some()
                && !view.databases.panel.explorer_loading
        });
        let requests = http.requests();
        assert_eq!(requests.len(), 1);
        assert!(
            requests[0].url.contains(
                "fen=rnbqkbnr%2Fpppppppp%2F8%2F8%2F3P4%2F8%2FPPP1PPPP%2FRNBQKBNR+b+KQkq+-+0+1"
            ),
            "{}",
            requests[0].url
        );
        assert_eq!(
            workspace.read_with(cx, |view, _| view.databases.panel.explorer_openings[0]
                .move_
                .clone()),
            "e5"
        );

        // An already stale generation is ignored by the result handler.
        workspace.update(cx, |view, _| {
            let before = view.databases.panel.explorer_openings.clone();
            let key = view.current_explorer_key().unwrap();
            let stale_generation = view.databases.panel.explorer_generation.saturating_sub(1);
            let applied = view.databases.panel.finish_explorer(
                stale_generation,
                key,
                Ok((
                    vec![OpeningRow {
                        move_: "Nf3".into(),
                        total: 9.0,
                        white: 3.0,
                        draw: 3.0,
                        black: 3.0,
                    }],
                    Vec::new(),
                )),
            );
            assert!(!applied);
            assert_eq!(view.databases.panel.explorer_openings, before);
        });
    }

    #[test]
    fn database_panel_table_formatting_and_error_mapping() {
        assert_eq!(format_count(0.0), "0");
        assert_eq!(format_count(1234567.0), "1,234,567");
        assert_eq!(format_count(1234.5), "1,234.5");
        assert_eq!(format_count(150.0), "150");

        assert_eq!(opening_percentage(25.0, 100.0), 25.0);
        assert_eq!(opening_percentage(10.0, 0.0), 0.0);
        assert_eq!(format_opening_percentage(33.333), "33%");
        assert_eq!(format_opening_percentage(100.0), "100%");
        assert_eq!(format_result_label(12.345), "12.3%");
        assert!(format_result_label(10.06).starts_with("10.1"));

        let (white, draw, black) = result_percentages(50.0, 25.0, 25.0).unwrap();
        assert!((white - 50.0).abs() < 1e-9);
        assert!((draw - 25.0).abs() < 1e-9);
        assert!((black - 25.0).abs() < 1e-9);
        let (w, d, b) = result_bar_fractions(50.0, 25.0, 25.0);
        assert!((w - 0.5).abs() < 1e-6);
        assert!((d - 0.25).abs() < 1e-6);
        assert!((b - 0.25).abs() < 1e-6);
        assert!((w + d + b - 1.0).abs() < 1e-6);
        assert!(result_percentages(0.0, 0.0, 0.0).is_none());
        assert_eq!(result_bar_fractions(0.0, 0.0, 0.0), (0.0, 0.0, 0.0));

        let rate_limited = ExplorerError::RateLimited {
            endpoint: ExplorerEndpoint::Lichess,
            status: 429,
            status_text: "Too Many Requests".into(),
            retry_after: Some(Duration::from_secs(7)),
        };
        let text = panel_explorer_error_text(&rate_limited);
        assert!(text.contains("rate limited"), "{text}");
        assert!(text.contains("retry after 7s"), "{text}");
        let no_retry = ExplorerError::RateLimited {
            endpoint: ExplorerEndpoint::Player,
            status: 429,
            status_text: String::new(),
            retry_after: None,
        };
        assert!(panel_explorer_error_text(&no_retry).contains("retry later"));
        let disabled = ExplorerError::NetworkDisabled {
            endpoint: ExplorerEndpoint::Masters,
        };
        let text = panel_explorer_error_text(&disabled);
        assert!(text.contains("network disabled by policy"), "{text}");
        assert!(text.contains("Network access is disabled"), "{text}");
        let unauthorized = ExplorerError::Unauthorized {
            endpoint: ExplorerEndpoint::Lichess,
            status: 401,
            status_text: "Unauthorized".into(),
        };
        assert!(panel_explorer_error_text(&unauthorized).contains("authentication required"));
    }

    #[test]
    fn database_panel_local_query_building_uses_board_position_and_filters() {
        let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        let options = LocalPanelOptions {
            player1: "Carlsen".into(),
            player2: "Caruana".into(),
            elo1_min: "2800".into(),
            elo1_max: "2900".into(),
            elo2_min: String::new(),
            elo2_max: String::new(),
            tournament: "Alpha".into(),
            start_date: "2026-01-01".into(),
            end_date: "2026-01-31".into(),
            sides: Sides::Any,
            outcome: Some("1-0".into()),
        };
        let stats = build_local_panel_query(&options, fen, None).unwrap();
        assert!(stats.options.is_none());
        assert_eq!(stats.player1.as_deref(), Some("Carlsen"));
        assert_eq!(stats.player2.as_deref(), Some("Caruana"));
        assert_eq!(stats.range1, Some((2800, 2900)));
        assert_eq!(stats.range2, None);
        assert_eq!(stats.tournament.as_deref(), Some("Alpha"));
        assert_eq!(stats.start_date.as_deref(), Some("2026.01.01"));
        assert_eq!(stats.end_date.as_deref(), Some("2026.01.31"));
        assert_eq!(stats.sides, Some(Sides::Any));
        assert_eq!(stats.outcome.as_deref(), Some("1-0"));
        let position = stats.position.as_ref().unwrap();
        assert_eq!(position.fen, fen);
        assert_eq!(position.type_, "exact");

        let games = build_local_panel_query(&options, fen, Some(2)).unwrap();
        let page = games.options.as_ref().unwrap();
        assert!(!page.skip_count);
        assert_eq!(page.page, Some(2));
        assert_eq!(page.page_size, Some(20));
        assert_eq!(page.sort, GameSort::AverageElo);
        assert_eq!(page.direction, SortDirection::Desc);
        assert_eq!(
            build_local_panel_query(&options, fen, Some(1))
                .unwrap()
                .position
                .unwrap()
                .fen,
            fen
        );

        let invalid_date = LocalPanelOptions {
            start_date: "01/2026".into(),
            ..options.clone()
        };
        assert!(build_local_panel_query(&invalid_date, fen, None).is_err());
        let invalid_elo = LocalPanelOptions {
            elo1_min: "3000".into(),
            elo1_max: "2000".into(),
            ..options.clone()
        };
        assert!(build_local_panel_query(&invalid_elo, fen, None).is_err());
        let engine_elo = LocalPanelOptions {
            elo1_min: "3200".into(),
            elo1_max: String::new(),
            ..options.clone()
        };
        assert_eq!(
            build_local_panel_query(&engine_elo, fen, None)
                .unwrap()
                .range1,
            Some((3200, 4000))
        );
        assert_eq!(parse_elo_range("3200", ""), Ok(Some((3200, 4000))));
        assert_eq!(parse_elo_range("", "3000"), Ok(Some((0, 3000))));
        assert_eq!(parse_elo_range("", ""), Ok(None));
        let ordered = LocalPanelOptions {
            start_date: "2026-02-01".into(),
            end_date: "2026-01-01".into(),
            ..options
        };
        assert!(build_local_panel_query(&ordered, fen, None).is_err());
    }

    #[gpui::test]
    fn add_dialog_web_catalog_error_retry_and_install_selects(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let pgn = write_fixture(scratch.path());
        let source = scratch.path().join("source.duckdb");
        let service = ec_db::DbService::default();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        runtime
            .block_on(service.convert_pgn(
                vec![pgn],
                source.clone(),
                None,
                "Catalog DB".into(),
                Some("Downloaded catalog database".into()),
                Arc::new(ec_db::NoopProgressSink),
                CancelToken::new(),
            ))
            .unwrap();
        drop(runtime);
        // Windows locks the file while the service has it open.
        drop(service);
        let db_bytes = std::fs::read(&source).unwrap();
        let catalog = serde_json::json!([{
            "title": "Catalog DB",
            "description": "Downloaded catalog database",
            "game_count": 3,
            "player_count": 4,
            "storage_size": db_bytes.len(),
            "downloadLink": "https://example.test/catalog-db.duckdb"
        }]);
        let http = TestHttp::new(vec![
            MockReply::status(503),
            MockReply::json(catalog),
            MockReply::bytes(db_bytes.clone()),
        ]);
        let (workspace, cx) = open_workspace(cx, profile.path());
        workspace.update(cx, |view, _| {
            view.set_catalog_test_backend(http.clone(), ec_accounts::NetworkPolicy::none());
        });
        workspace.update(cx, |view, cx| view.navigate_sidebar(Page::Databases, cx));
        cx.run_until_parked();
        let add = cx.debug_bounds("db-add").unwrap().center();
        cx.simulate_click(add, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("db-add-tab-web").is_some());
        assert!(cx.debug_bounds("db-add-tab-import").is_some());
        assert!(cx.debug_bounds("db-add-tab-open").is_some());
        wait_until(cx, &workspace, |view, _| {
            view.databases.add_open
                && !view.databases.catalog_loading
                && view.databases.catalog_error == t("Couldn't load the list of downloads")
        });
        assert!(cx.debug_bounds("db-add-retry").is_some());
        let retry = cx.debug_bounds("db-add-retry").unwrap().center();
        cx.simulate_click(retry, Default::default());
        cx.run_until_parked();
        wait_until(cx, &workspace, |view, _| {
            view.databases.catalog_entries.len() == 1
                && !view.databases.catalog_loading
                && view.databases.catalog_error.is_empty()
        });
        assert_eq!(
            http.requests()[0].url,
            "https://www.encroissant.org/databases"
        );
        assert_eq!(
            http.requests()[1].url,
            "https://www.encroissant.org/databases"
        );
        let install = cx.debug_bounds("db-install-0").unwrap().center();
        cx.simulate_click(install, Default::default());
        cx.run_until_parked();
        let target = profile.path().join("databases/Catalog DB.duckdb");
        wait_until(cx, &workspace, |view, _| {
            view.databases.downloads.is_empty()
                && view.databases.selected.as_ref() == Some(&target)
                && view.databases.entries.iter().any(|entry| {
                    entry.path == target
                        && entry
                            .info
                            .as_ref()
                            .is_some_and(|info| info.title == "Catalog DB")
                })
        });
        assert!(target.is_file());
        workspace.read_with(cx, |view, _| view.databases.service.db.clear_all_caches());
        assert_eq!(std::fs::read(&target).unwrap(), db_bytes);
        assert_eq!(
            workspace.read_with(cx, |view, _| view
                .databases
                .entries
                .iter()
                .find(|entry| entry.path == target)
                .map(|entry| entry.managed)),
            Some(true)
        );
        let before = http.request_count();
        workspace.update(cx, |view, cx| view.database_install_catalog(0, cx));
        cx.run_until_parked();
        assert_eq!(http.request_count(), before);
        workspace.update(cx, |view, cx| view.database_close_add_dialog(cx));
        cx.run_until_parked();
        assert!(!workspace.read_with(cx, |view, _| view.databases.add_open));
    }
    #[gpui::test]
    fn existing_preview_databases_json_loads(cx: &mut TestAppContext) {
        let profile = tempfile::tempdir().unwrap();
        let opened = profile.path().join("legacy.duckdb");
        std::fs::write(
            profile.path().join(STATE_FILE),
            serde_json::json!({
                "opened": [opened],
                "reference": opened,
            })
            .to_string(),
        )
        .unwrap();
        let raw = std::fs::read(profile.path().join(STATE_FILE)).unwrap();
        let parsed: DatabaseProfileState = serde_json::from_slice(&raw).unwrap();
        assert_eq!(parsed.opened, vec![opened.clone()]);
        assert_eq!(parsed.reference, Some(opened.clone()));
        let (workspace, cx) = open_workspace(cx, profile.path());
        workspace.read_with(cx, |view, _| {
            assert_eq!(view.databases.state.opened, vec![opened.clone()]);
        });
    }
}
