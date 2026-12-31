//! Fakes and window tests for database pages and the explorer panel.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use kingfisher_app::browse_databases::{
    DatabaseCatalogPort, DatabaseFile, DatabaseInfo, DatabaseRename, ManageDatabasesError,
};
use kingfisher_app::create_database::{
    CreateDatabaseError, CreateDatabasePort, CreateDatabaseRequest, CreatedDatabase,
};
use kingfisher_app::explore_position::{
    ExplorePositionError, ExplorePositionPort, PositionStats,
};
use kingfisher_app::export_games::{
    ExportGamesError, ExportGamesPort, ExportJob, ExportTargetPort, PgnWriter,
};
use kingfisher_app::find_games::{
    FindGamesError, FindGamesJob, FindGamesPort, FindGamesResult, GameCursor, GameRow,
    ListPlayersJob, ListTournamentsJob, LoadGameJob, PlayerCursor, PlayerPage, TournamentCursor,
    TournamentPage,
};
use kingfisher_app::import_games::{
    ImportEvent, ImportGamesError, ImportGamesPort, ImportJob, ImportPhase, ImportProgress,
    ImportSummary,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::game_tree::GameTree;

use super::lock;

pub(super) struct FakeDatabases {
    state: Arc<Mutex<DatabaseState>>,
}

struct DatabaseState {
    files: Vec<DatabaseFile>,
    infos: HashMap<PathBuf, Result<DatabaseInfo, ManageDatabasesError>>,
    rows: HashMap<PathBuf, Vec<GameRow>>,
    trees: HashMap<(PathBuf, u64), GameTree>,
    explore_results: VecDeque<Result<PositionStats, ExplorePositionError>>,
    explore_requests: Vec<(PathBuf, shakmaty::Chess)>,
    create_calls: Vec<CreateDatabaseRequest>,
    import_calls: Vec<(PathBuf, Vec<PathBuf>)>,
    export_calls: Vec<(PathBuf, PathBuf)>,
    export_files: HashMap<PathBuf, Vec<u8>>,
    removed: Vec<PathBuf>,
    renamed: Vec<DatabaseRename>,
}

pub(super) fn default_info(title: &str, games: u64) -> DatabaseInfo {
    DatabaseInfo {
        title: title.into(),
        description: String::new(),
        games,
        players: 1,
        first_year: Some(2024),
        last_year: Some(2024),
    }
}

impl Default for FakeDatabases {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(DatabaseState {
                files: Vec::new(),
                infos: HashMap::new(),
                rows: HashMap::new(),
                trees: HashMap::new(),
                explore_results: VecDeque::new(),
                explore_requests: Vec::new(),
                create_calls: Vec::new(),
                import_calls: Vec::new(),
                export_calls: Vec::new(),
                export_files: HashMap::new(),
                removed: Vec::new(),
                renamed: Vec::new(),
            })),
        }
    }
}

impl FakeDatabases {
    pub(super) fn add_database(&self, path: PathBuf, info: DatabaseInfo, rows: Vec<GameRow>) {
        let mut state = lock(&self.state);
        state.files.push(DatabaseFile {
            bytes: 4096,
            path: path.clone(),
        });
        state.infos.insert(path.clone(), Ok(info));
        state.rows.insert(path, rows);
    }

    pub(super) fn set_tree(&self, database: PathBuf, id: u64, tree: GameTree) {
        lock(&self.state).trees.insert((database, id), tree);
    }

    pub(super) fn push_explore(&self, result: Result<PositionStats, ExplorePositionError>) {
        lock(&self.state).explore_results.push_back(result);
    }

    pub(super) fn explore_requests(&self) -> Vec<PathBuf> {
        lock(&self.state)
            .explore_requests
            .iter()
            .map(|(database, _)| database.clone())
            .collect()
    }

    pub(super) fn create_calls(&self) -> Vec<CreateDatabaseRequest> {
        lock(&self.state).create_calls.clone()
    }

    pub(super) fn import_calls(&self) -> Vec<(PathBuf, Vec<PathBuf>)> {
        lock(&self.state).import_calls.clone()
    }

    pub(super) fn export_files(&self) -> HashMap<PathBuf, Vec<u8>> {
        lock(&self.state).export_files.clone()
    }
}

impl DatabaseCatalogPort for FakeDatabases {
    fn list(
        &self,
        _folder: &Path,
        cancel: &Cancel,
    ) -> Result<Vec<DatabaseFile>, ManageDatabasesError> {
        if cancel.is_cancelled() {
            return Err(ManageDatabasesError::Cancelled);
        }
        Ok(lock(&self.state).files.clone())
    }

    fn inspect(&self, path: &Path, cancel: &Cancel) -> Result<DatabaseInfo, ManageDatabasesError> {
        if cancel.is_cancelled() {
            return Err(ManageDatabasesError::Cancelled);
        }
        lock(&self.state)
            .infos
            .get(path)
            .cloned()
            .unwrap_or_else(|| Ok(default_info("Database", 0)))
    }

    fn rename(&self, rename: &DatabaseRename) -> Result<(), ManageDatabasesError> {
        let mut state = lock(&self.state);
        state.renamed.push(rename.clone());
        if let Some(file) = state.files.iter_mut().find(|file| file.path == rename.from) {
            file.path = rename.to.clone();
        }
        if let Some(info) = state.infos.remove(&rename.from) {
            state.infos.insert(rename.to.clone(), info);
        }
        if let Some(rows) = state.rows.remove(&rename.from) {
            state.rows.insert(rename.to.clone(), rows);
        }
        Ok(())
    }

    fn remove(&self, path: &Path) -> Result<(), ManageDatabasesError> {
        let mut state = lock(&self.state);
        state.removed.push(path.to_path_buf());
        state.files.retain(|file| file.path != path);
        state.infos.remove(path);
        state.rows.remove(path);
        Ok(())
    }
}

impl CreateDatabasePort for FakeDatabases {
    fn create_database(
        &self,
        request: &CreateDatabaseRequest,
        cancel: &Cancel,
    ) -> Result<CreatedDatabase, CreateDatabaseError> {
        if cancel.is_cancelled() {
            return Err(CreateDatabaseError::Cancelled);
        }
        let mut state = lock(&self.state);
        state.create_calls.push(request.clone());
        state.files.push(DatabaseFile {
            path: request.target.clone(),
            bytes: 4096,
        });
        state.infos.insert(
            request.target.clone(),
            Ok(DatabaseInfo {
                title: request.title.clone(),
                description: request.description.clone(),
                games: 0,
                players: 0,
                first_year: None,
                last_year: None,
            }),
        );
        Ok(CreatedDatabase {
            path: request.target.clone(),
            title: request.title.clone(),
            description: request.description.clone(),
        })
    }
}

impl ImportGamesPort for FakeDatabases {
    fn import_games(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportGamesError> {
        if job.cancel.is_cancelled() {
            return Err(ImportGamesError::Cancelled);
        }
        let mut state = lock(&self.state);
        state
            .import_calls
            .push((job.request.database.clone(), job.request.sources.clone()));
        let total: u64 = job.request.sources.len() as u64 + 1;
        (job.on_event)(ImportEvent::Progress(ImportProgress {
            bytes_read: total,
            games: total,
            damaged_games: 0,
            phase: ImportPhase::Reading,
        }));
        Ok(ImportSummary {
            bytes_read: total,
            games: total,
            skipped_games: 0,
            damaged_games: 0,
        })
    }
}

impl ExportGamesPort for FakeDatabases {
    fn export_games(&self, job: ExportJob<'_>) -> Result<(), ExportGamesError> {
        if job.cancel.is_cancelled() {
            return Err(ExportGamesError::Cancelled);
        }
        lock(&self.state)
            .export_calls
            .push((job.query.database.clone(), job.query.database.clone()));
        (job.write_game)("[Event \"Fake\"]\n\n1. e4 *\n\n")
    }
}

impl ExportTargetPort for FakeDatabases {
    fn open_writer(&self, target: &Path) -> Result<Box<dyn PgnWriter>, ExportGamesError> {
        Ok(Box::new(FakeWriter {
            state: Arc::clone(&self.state),
            target: target.to_path_buf(),
            bytes: Vec::new(),
        }))
    }
}

struct FakeWriter {
    state: Arc<Mutex<DatabaseState>>,
    target: PathBuf,
    bytes: Vec<u8>,
}

impl PgnWriter for FakeWriter {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ExportGamesError> {
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn commit(self: Box<Self>) -> Result<(), ExportGamesError> {
        lock(&self.state)
            .export_files
            .insert(self.target.clone(), self.bytes.clone());
        Ok(())
    }

    fn abort(self: Box<Self>) {}
}

impl FindGamesPort for FakeDatabases {
    fn find_games(&self, job: FindGamesJob<'_>) -> Result<FindGamesResult, FindGamesError> {
        if job.cancel.is_cancelled() {
            return Err(FindGamesError::Cancelled);
        }
        let rows = lock(&self.state)
            .rows
            .get(&job.request.database)
            .cloned()
            .unwrap_or_default();
        let filtered: Vec<GameRow> = rows
            .into_iter()
            .filter(|row| matches_filter(row, &job.request.filter))
            .collect();
        let after = job.request.after;
        let matching: Vec<GameRow> = filtered
            .into_iter()
            .filter(|row| after.is_none_or(|cursor| row.id > cursor.id))
            .take(job.request.limit)
            .collect();
        let returned = matching.len();
        let total = if after.is_none() {
            Some(lock(&self.state).rows.get(&job.request.database).map_or(0, |rows| {
                rows.iter().filter(|row| matches_filter(row, &job.request.filter)).count() as u64
            }))
        } else {
            None
        };
        let next = matching.last().map(|row| GameCursor {
            sort_key: 0,
            id: row.id,
        });
        if let Some(total) = total {
            (job.on_event)(kingfisher_app::find_games::FindGamesEvent::Hits(matching));
            (job.on_event)(kingfisher_app::find_games::FindGamesEvent::Count(total));
        } else {
            (job.on_event)(kingfisher_app::find_games::FindGamesEvent::Hits(matching));
        }
        Ok(FindGamesResult {
            total,
            returned,
            next,
        })
    }

    fn list_players(&self, job: ListPlayersJob<'_>) -> Result<PlayerPage, FindGamesError> {
        if job.cancel.is_cancelled() {
            return Err(FindGamesError::Cancelled);
        }
        let rows = lock(&self.state)
            .rows
            .get(&job.request.database)
            .cloned()
            .unwrap_or_default();
        let mut players: HashMap<String, (Option<i32>, u64)> = HashMap::new();
        for row in rows {
            for (name, rating) in [
                (row.white.clone(), row.white_rating),
                (row.black.clone(), row.black_rating),
            ] {
                if let Some(name) = name {
                    let entry = players.entry(name).or_insert((None, 0));
                    entry.1 += 1;
                    if let Some(rating) = rating {
                        entry.0 = Some(entry.0.map_or(rating, |old: i32| old.max(rating)));
                    }
                }
            }
        }
        let mut rows: Vec<_> = players
            .into_iter()
            .filter(|(name, _)| {
                job.request.text.as_ref().is_none_or(|text| {
                    name.to_lowercase().contains(&text.to_lowercase())
                })
            })
            .map(|(name, (highest_rating, games))| {
                kingfisher_app::find_games::PlayerRow {
                    name,
                    highest_rating,
                    games,
                }
            })
            .collect();
        rows.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| a.name.cmp(&b.name)));
        let total = rows.len() as u64;
        let next = rows.last().map(|row| PlayerCursor {
            sort_key: row.games as i64,
            name: row.name.clone(),
        });
        Ok(PlayerPage { rows, total, next })
    }

    fn list_tournaments(
        &self,
        job: ListTournamentsJob<'_>,
    ) -> Result<TournamentPage, FindGamesError> {
        if job.cancel.is_cancelled() {
            return Err(FindGamesError::Cancelled);
        }
        let rows = lock(&self.state)
            .rows
            .get(&job.request.database)
            .cloned()
            .unwrap_or_default();
        let mut counts: HashMap<String, u64> = HashMap::new();
        for row in rows {
            if let Some(event) = row.event {
                *counts.entry(event).or_insert(0) += 1;
            }
        }
        let mut rows: Vec<_> = counts
            .into_iter()
            .filter(|(name, _)| {
                job.request.text.as_ref().is_none_or(|text| {
                    name.to_lowercase().contains(&text.to_lowercase())
                })
            })
            .map(|(name, games)| kingfisher_app::find_games::TournamentRow { name, games })
            .collect();
        rows.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| a.name.cmp(&b.name)));
        let total = rows.len() as u64;
        let next = rows.last().map(|row| TournamentCursor {
            sort_key: row.games as i64,
            name: row.name.clone(),
        });
        Ok(TournamentPage { rows, total, next })
    }

    fn load_game(&self, job: LoadGameJob<'_>) -> Result<GameTree, FindGamesError> {
        if job.cancel.is_cancelled() {
            return Err(FindGamesError::Cancelled);
        }
        lock(&self.state)
            .trees
            .get(&(job.request.database.clone(), job.request.id.0))
            .cloned()
            .ok_or(FindGamesError::GameNotFound(job.request.id))
    }
}

fn matches_filter(row: &GameRow, filter: &kingfisher_app::filter_games::GameFilter) -> bool {
    filter.players.iter().all(|player| {
        player.name.as_ref().is_none_or(|name| {
            let needle = name.to_lowercase();
            row.white
                .as_ref()
                .is_some_and(|value| value.to_lowercase().contains(&needle))
                || row
                    .black
                    .as_ref()
                    .is_some_and(|value| value.to_lowercase().contains(&needle))
        })
    }) && filter.event.as_ref().is_none_or(|event| row.event.as_ref() == Some(event))
}

impl ExplorePositionPort for FakeDatabases {
    fn explore_position(
        &self,
        job: kingfisher_app::explore_position::ExplorePositionJob<'_>,
    ) -> Result<PositionStats, ExplorePositionError> {
        if job.cancel.is_cancelled() {
            return Err(ExplorePositionError::Cancelled);
        }
        let mut state = lock(&self.state);
        state
            .explore_requests
            .push((job.request.database.clone(), job.request.position.clone()));
        state
            .explore_results
            .pop_front()
            .unwrap_or_else(|| Ok(PositionStats::default()))
    }
}

use gpui::{InputEvent, Modifiers, TestAppContext};
use kingfisher_app::edit_game::GameOrigin;
use kingfisher_app::find_games::GameId;
use kingfisher_domain::game_tree::Outcome;
use kingfisher_domain::parse_pgn::parse_game;

use super::{Harness, click_debug, draw, open_workspace, pump_ui, settle, workspace_click};

fn game_row(id: u64, white: &str, black: &str) -> GameRow {
    GameRow {
        id: GameId(id),
        white: Some(white.into()),
        white_rating: Some(2500),
        white_title: None,
        black: Some(black.into()),
        black_rating: Some(2400),
        black_title: None,
        event: Some("Test Open".into()),
        site: None,
        round: None,
        date: Some("2024.01.01".into()),
        result: Outcome::WhiteWins,
        time_control: None,
        ply_count: 2,
        matched_ply: None,
    }
}

fn seeded_harness() -> (Harness, PathBuf) {
    let harness = Harness::new();
    let path = harness.dir.join("databases").join("games.duckdb");
    harness
        .databases
        .add_database(path.clone(), default_info("Games", 2), vec![
            game_row(7, "Magnus", "Hikaru"),
            game_row(8, "Fabiano", "Ding"),
        ]);
    harness
        .databases
        .set_tree(path.clone(), 7, parse_game("1. e4 e5 *").tree);
    (harness, path)
}

fn double_click(visual: &mut gpui::VisualTestContext, bounds: gpui::Bounds<gpui::Pixels>) {
    visual.update(|window, cx| {
        window.dispatch_event(
            gpui::MouseDownEvent {
                position: bounds.center(),
                modifiers: Modifiers::none(),
                button: gpui::MouseButton::Left,
                click_count: 2,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(
            gpui::MouseUpEvent {
                position: bounds.center(),
                modifiers: Modifiers::none(),
                button: gpui::MouseButton::Left,
                click_count: 2,
            }
            .to_platform_input(),
            cx,
        );
    });
    visual.run_until_parked();
}

#[gpui::test]
async fn databases_page_opens_find_games_and_returns_preserving_state(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("manage-databases-view").is_some());
    click_debug(&mut visual, "manage-row-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("find-games-view").is_some());
    assert!(visual.debug_bounds("find-game-row-0").is_some());
    click_debug(&mut visual, "find-tab-players");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("find-player-row-0").is_some());
    click_debug(&mut visual, "sidebar-engines");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    draw(&mut visual);
    assert!(visual.debug_bounds("find-games-view").is_some());
    let tab = workspace_click(&handle, &mut visual, |ws, cx| {
        ws.databases
            .find
            .state
            .as_ref()
            .map(|state| state.tab())
            .unwrap_or(kingfisher_app::find_games::FindGamesTab::Games)
    });
    assert_eq!(tab, kingfisher_app::find_games::FindGamesTab::Players);
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| {
            ws.databases.explorer.database.clone()
        }),
        Some(database)
    );
    click_debug(&mut visual, "find-back");
    draw(&mut visual);
    assert!(visual.debug_bounds("manage-databases-view").is_some());
}

#[gpui::test]
async fn open_game_makes_a_selected_database_tab_and_saves_as_pgn(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "manage-row-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let row = visual.debug_bounds("find-game-row-0").expect("row");
    double_click(&mut visual, row);
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    let target = harness.dir.join("saved.pgn");
    let origin_ok = workspace_click(&handle, &mut visual, |ws, _| {
        let tab = ws.tabs.active_tab().expect("active");
        let game = tab.content().as_game().expect("game");
        game.origin()
            == &GameOrigin::Database(kingfisher_app::edit_game::DatabasePlace {
                path: database.clone(),
                game_id: 7,
            })
    });
    assert!(origin_ok);
    harness.prompts.push_new_path(Ok(Some(target.clone())));
    visual.simulate_keystrokes("ctrl-s");
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    assert!(harness.fs.text(&target).is_some_and(|text| text.contains("e4")));
    let still_database = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .is_some_and(|game| matches!(game.origin(), GameOrigin::File(_)))
    });
    assert!(still_database, "saved copy becomes a PGN file tab");
}

#[gpui::test]
async fn explorer_follows_visible_position_plays_moves_and_remembers_database(
    cx: &mut TestAppContext,
) {
    let (harness, database) = seeded_harness();
    let stats = PositionStats {
        total: 5,
        moves: vec![kingfisher_app::explore_position::MoveStats {
            chess_move: "e2e4".parse::<shakmaty::uci::UciMove>()
                .expect("uci")
                .to_move(&shakmaty::Chess::new())
                .expect("move"),
            san: "e4".into(),
            games: 5,
            white_wins: 3,
            draws: 1,
            black_wins: 1,
            average_rating: Some(2400.0),
            last_year: Some(2024),
        }],
    };
    harness.databases.push_explore(Ok(stats));
    harness.databases.push_explore(Ok(PositionStats::default()));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "manage-row-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let row = visual.debug_bounds("find-game-row-0").expect("row");
    double_click(&mut visual, row);
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    draw(&mut visual);
    let before = harness.databases.explore_requests().len();
    click_debug(&mut visual, "game-panel-tab-explorer");
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    draw(&mut visual);
    assert!(visual.debug_bounds("explore-position-view").is_some());
    assert_eq!(harness.databases.explore_requests().len(), before + 1);
    visual.executor().advance_clock(crate::explore_position::UPDATE_DELAY);
    visual.run_until_parked();
    draw(&mut visual);
    let move_row = visual.debug_bounds("explore-move-0").expect("move row");
    visual.simulate_click(move_row.center(), Modifiers::none());
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    let moved = workspace_click(&handle, &mut visual, |ws, _| {
        let game = ws.tabs.active_tab().and_then(|tab| tab.content().as_game());
        game.is_some_and(|game| game.selected() != game.tree().root())
    });
    assert!(moved);
    // Hidden panel does not search when the board moves.
    click_debug(&mut visual, "game-panel-tab-moves");
    draw(&mut visual);
    let after_hide = harness.databases.explore_requests().len();
    visual.simulate_keystrokes("right");
    settle(&mut visual, &harness);
    assert_eq!(harness.databases.explore_requests().len(), after_hide);
}

#[gpui::test]
async fn explorer_uses_remembered_database_after_restart(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "manage-row-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "manage-open");
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| {
            ws.databases.explorer.database.clone()
        }),
        Some(database.clone())
    );
    drop(handle);
    let restarted = harness.restarted();
    let (_handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &restarted);
    draw(&mut visual);
    click_debug(&mut visual, "game-panel-tab-explorer");
    settle(&mut visual, &restarted);
    pump_ui(&mut visual);
    assert_eq!(restarted.databases.explore_requests(), vec![database]);
}

#[gpui::test]
async fn import_runs_across_pages_and_quit_asks_while_it_runs(cx: &mut TestAppContext) {
    let (harness, database) = seeded_harness();
    let pgn = harness.dir.join("import.pgn");
    harness.fs.put(&pgn, "[White \"A\"]\n\n1. e4 *\n");
    harness.prompts.push_paths(Ok(Some(vec![pgn.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-databases");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "manage-row-0");
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "manage-import");
    pump_ui(&mut visual);
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.databases.browse.state.import.is_running()
    }));
    click_debug(&mut visual, "sidebar-board");
    draw(&mut visual);
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.databases.browse.state.import.is_running()
    }));
    visual.simulate_close();
    visual.run_until_parked();
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    pump_ui(&mut visual);
    assert_eq!(
        harness.databases.import_calls(),
        vec![(database, vec![pgn])]
    );
    assert!(workspace_click(&handle, &mut visual, |ws, _| {
        ws.databases.browse.state.import.summary().is_some()
    }));
}
