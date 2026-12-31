//! Databases in memory for the window tests.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use kingfisher_app::browse_databases::{
    DatabaseCatalogPort, DatabaseFile, DatabaseInfo, DatabaseRename, ManageDatabasesError,
};
use kingfisher_app::clean_database::{CleanDatabaseError, CleanDatabasePort, CleanReport};
use kingfisher_app::create_database::{
    CreateDatabaseError, CreateDatabasePort, CreateDatabaseRequest, CreatedDatabase,
};
use kingfisher_app::explore_position::{ExplorePositionError, ExplorePositionPort, PositionStats};
use kingfisher_app::export_games::{
    ExportGamesError, ExportGamesPort, ExportJob, ExportSelection, ExportTargetPort, PgnWriter,
};
use kingfisher_app::find_games::{
    CollectGamesJob, FindGamesError, FindGamesJob, FindGamesPort, FindGamesResult, GameCursor,
    GameId, GameRow, ListPlayersJob, ListTournamentsJob, LoadGameJob, PlayerCursor, PlayerPage,
    TournamentCursor, TournamentPage,
};
use kingfisher_app::import_games::{
    ImportEvent, ImportGamesError, ImportGamesPort, ImportJob, ImportPhase, ImportProgress,
    ImportSummary,
};
use kingfisher_app::insert_game::{InsertGameError, InsertGamePort, InsertGameRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::summarize_player::{
    PlayerGame, Speed, SummarizePlayerError, SummarizePlayerPort,
};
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
    /// The chosen games of every export; none for whole databases.
    exported: Vec<Option<Vec<kingfisher_app::export_games::GameId>>>,
    export_files: HashMap<PathBuf, Vec<u8>>,
    removed: Vec<PathBuf>,
    renamed: Vec<DatabaseRename>,
    cleaned: Vec<PathBuf>,
    clean_error: Option<CleanDatabaseError>,
    inserted: Vec<InsertGameRequest>,
    insert_error: Option<InsertGameError>,
    /// Every player whose games were read.
    read_players: Vec<String>,
    player_error: Option<SummarizePlayerError>,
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
                exported: Vec::new(),
                export_files: HashMap::new(),
                removed: Vec::new(),
                renamed: Vec::new(),
                cleaned: Vec::new(),
                clean_error: None,
                inserted: Vec::new(),
                insert_error: None,
                read_players: Vec::new(),
                player_error: None,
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

    /// Adds a game as an import by the real adapter would.
    pub(super) fn add_row(&self, database: &Path, row: GameRow) {
        let mut state = lock(&self.state);
        state
            .rows
            .entry(database.to_path_buf())
            .or_default()
            .push(row);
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

    /// The next change of a database fails.
    pub(super) fn fail_change(&self, error: CleanDatabaseError) {
        lock(&self.state).clean_error = Some(error);
    }

    pub(super) fn read_players(&self) -> Vec<String> {
        lock(&self.state).read_players.clone()
    }

    pub(super) fn fail_next_player(&self, error: SummarizePlayerError) {
        lock(&self.state).player_error = Some(error);
    }

    pub(super) fn exported(&self) -> Vec<Option<Vec<kingfisher_app::export_games::GameId>>> {
        lock(&self.state).exported.clone()
    }

    /// The next game written into a database fails.
    pub(super) fn fail_insert(&self, error: InsertGameError) {
        lock(&self.state).insert_error = Some(error);
    }

    pub(super) fn inserted(&self) -> Vec<InsertGameRequest> {
        lock(&self.state).inserted.clone()
    }

    pub(super) fn cleaned(&self) -> Vec<PathBuf> {
        lock(&self.state).cleaned.clone()
    }

    pub(super) fn renamed(&self) -> Vec<DatabaseRename> {
        lock(&self.state).renamed.clone()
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
        if let Some(mut info) = state.infos.remove(&rename.from) {
            if let Ok(info) = &mut info {
                info.title.clone_from(&rename.title);
                info.description.clone_from(&rename.description);
            }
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

impl CleanDatabasePort for FakeDatabases {
    fn delete_games(&self, database: &Path, games: &[u64]) -> Result<u64, CleanDatabaseError> {
        let mut state = lock(&self.state);
        if let Some(error) = state.clean_error.take() {
            return Err(error);
        }
        let rows = state.rows.entry(database.to_path_buf()).or_default();
        let before = rows.len();
        rows.retain(|row| !games.contains(&row.id.0));
        Ok((before - rows.len()) as u64)
    }

    fn clean_up(
        &self,
        database: &Path,
        cancel: &Cancel,
    ) -> Result<CleanReport, CleanDatabaseError> {
        let mut state = lock(&self.state);
        if cancel.is_cancelled() {
            return Err(CleanDatabaseError::Cancelled);
        }
        if let Some(error) = state.clean_error.take() {
            return Err(error);
        }
        state.cleaned.push(database.to_path_buf());
        Ok(CleanReport {
            empty_games: 1,
            bytes_before: 8192,
            bytes_after: 4096,
        })
    }
}

impl InsertGamePort for FakeDatabases {
    fn insert_game(&self, request: &InsertGameRequest) -> Result<u64, InsertGameError> {
        let mut state = lock(&self.state);
        if let Some(error) = state.insert_error.take() {
            return Err(error);
        }
        state.inserted.push(request.clone());
        // New games get numbers no other test game has.
        Ok(request
            .replaces
            .unwrap_or(100 + state.inserted.len() as u64))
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
            bytes_total: total,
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
        lock(&self.state).exported.push(match &job.query.selection {
            ExportSelection::All => None,
            ExportSelection::Games(games) => Some(games.clone()),
        });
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

    fn discard(&self, target: &Path) {
        lock(&self.state).export_files.remove(target);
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

impl SummarizePlayerPort for FakeDatabases {
    fn list_games(
        &self,
        database: &Path,
        player: &str,
        _cancel: &Cancel,
    ) -> Result<Vec<PlayerGame>, SummarizePlayerError> {
        let mut state = lock(&self.state);
        state.read_players.push(player.to_owned());
        if let Some(error) = state.player_error.take() {
            return Err(error);
        }
        let rows = state.rows.get(database).into_iter().flatten();
        let game = |row: &GameRow| {
            let white = row.white.as_deref() == Some(player);
            let speeds = [Speed::Blitz, Speed::Bullet];
            (white || row.black.as_deref() == Some(player)).then(|| PlayerGame {
                white,
                outcome: row.result,
                rating: Some(2800),
                date: 20_240_102,
                speed: speeds.get(usize::from(white)).copied(),
                opening: Some("Sicilian Defense"),
            })
        };
        Ok(rows.filter_map(game).collect())
    }
}

impl FindGamesPort for FakeDatabases {
    fn collect_games(&self, job: CollectGamesJob<'_>) -> Result<Vec<GameId>, FindGamesError> {
        let state = lock(&self.state);
        let rows = state.rows.get(&job.request.database).into_iter().flatten();
        let found = rows.filter(|row| matches_filter(row, &job.request.filter));
        Ok(found.map(|row| row.id).collect())
    }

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
            Some(
                lock(&self.state)
                    .rows
                    .get(&job.request.database)
                    .map_or(0, |rows| {
                        rows.iter()
                            .filter(|row| matches_filter(row, &job.request.filter))
                            .count() as u64
                    }),
            )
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
            let sides = [(row.white, row.white_rating), (row.black, row.black_rating)];
            for (name, rating) in sides.into_iter().filter_map(|(name, r)| Some((name?, r))) {
                let entry = players.entry(name).or_insert((None, 0));
                entry.1 += 1;
                entry.0 = entry.0.max(rating);
            }
        }
        let mut rows: Vec<_> = players
            .into_iter()
            .filter(|(name, _)| {
                job.request
                    .text
                    .as_ref()
                    .is_none_or(|text| name.to_lowercase().contains(&text.to_lowercase()))
            })
            .map(
                |(name, (highest_rating, games))| kingfisher_app::find_games::PlayerRow {
                    name,
                    highest_rating,
                    games,
                },
            )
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
                job.request
                    .text
                    .as_ref()
                    .is_none_or(|text| name.to_lowercase().contains(&text.to_lowercase()))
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
    }) && filter
        .event
        .as_ref()
        .is_none_or(|event| row.event.as_ref() == Some(event))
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
