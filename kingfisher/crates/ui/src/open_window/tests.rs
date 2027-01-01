#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "workspace routes exercise several focus contexts in one window"
)]

mod analyse_position;
mod arrange_questions;
mod browse_files;
mod change_keys;
mod change_settings;
mod close_activities;
mod close_window;
mod connect_account;
mod count_entries;
mod find_help;
mod insert_game;
mod install_engines;
mod move_focus;
mod name_tabs;
mod navigate_tabs;
mod open_files;
mod open_launch;
mod open_neighbour;
mod paste_game;
mod play_games;
mod practice_openings;
mod remember_window;
mod report_failures;
mod restore_session;
mod review_games;
mod run_engines;
mod save_games;
mod save_image;
mod save_into_file;
mod save_unasked;
mod set_up_position;
mod show_databases;
mod show_explorer;
mod show_pages;
mod show_sections;
mod show_start;
mod show_tabs;
mod solve_puzzles;
mod start_restoring;
mod store_accounts;
mod store_databases;
mod store_files;
mod store_folders;
mod store_online;
mod summarize_player;

use super::start_environment::{
    AnalysisPorts, DatabasePorts, DownloadEngines, EnginePorts, FilePorts, GamePorts,
    NewPathPrompt, OpenFileShelf, PlayPorts, PlayRuntime, PracticePorts, ProbeEngine, PromptError,
    PromptPaths, PuzzlePorts, ReviewPorts, Services, SpawnJobs, StartAnalysis, WorkspacePorts,
};
use super::{AnalysisControl, Workspace, open_window};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;
use futures_channel::mpsc::UnboundedSender;
use futures_util::future::BoxFuture;
use gpui::{
    App, Focusable, Modifiers, MouseButton, TestAppContext, VisualTestContext, WindowHandle,
};
use kingfisher_app::allow_network::{NetworkPermission, RequestError};
use kingfisher_app::analyse_position::{
    AnalyseError, AnalysisSnapshot, EngineAnalysis, EngineConfig, EngineStatus, PositionPath,
    ShownLines,
};
use kingfisher_app::browse_files::{
    BrowseError, EntryPath, EntryStatus, FileEntry, FileKind, FileShelf, GameCounter, MoveEntry,
    NewFile, NewFolder, RenameEntry,
};
use kingfisher_app::install_engine::{
    DownloadedEngine, EngineEntry, EngineError as CatalogueError, EngineTarget,
    INSTALLED_ENGINES_KEY, InstalledEngines, stable_engine_id,
};
use kingfisher_app::locate_game::FileStamp;
use kingfisher_app::open_game::{FileBytes, GameFileReader, Launch, OpenGameError};
use kingfisher_app::play_sound::port::{PlayRequest, SoundPlayer};
use kingfisher_app::practice_openings::PracticeStore;
use kingfisher_app::remember_choice::{ChoiceStore, MemoryStore, StoreError};
use kingfisher_app::restore_session::{
    FileMeta, QuarantineReason, RestoreSessionError, SessionFilePort,
};
use kingfisher_app::run_engine::EngineId;
use kingfisher_app::run_engine::{
    EngineBinary, EngineDescription, EngineError, EngineLogDirection, EngineLogEntry, EngineOption,
    MultiPv, OptionValue, ScoreBound, SearchLine,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::save_game::{
    PlanExpectation, ReadFile, SaveFilePort, SaveGameError, SavePlan, WrittenFile,
};
use kingfisher_app::save_image::{ImageKind, SaveImageError, SaveImagePort};
use kingfisher_domain::position_score::Score;
use play_games::FakePlay;
use practice_openings::FakePractice;
use run_engines::{FakeAnalysis, FakeDownloads, FakeProbe};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move, Position};
use solve_puzzles::FakePuzzles;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use store_files::MemoryFs;
use store_folders::{FakeOpener, FakeShelf, test_entry};

const PGN_ONE: &str = "[Event \"One\"]\n[White \"Alice\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";

const PGN_TWO: &str =
    "[Event \"Two\"]\n[White \"Carol\"]\n[Black \"Dave\"]\n[Result \"0-1\"]\n\n1. d4 d5 1... 0-1\n";
const PGN_GAME: &str = "[Event \"Test\"]\n[White \"Garry\"]\n[Black \"Veselin\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[derive(Default)]
struct QueueJobs {
    queue: Mutex<VecDeque<Box<dyn FnOnce() + Send>>>,
    drop_next: AtomicBool,
}

impl QueueJobs {
    fn pending(&self) -> usize {
        lock(&self.queue).len()
    }

    fn run_next(&self) -> bool {
        let work = lock(&self.queue).pop_front();
        if let Some(work) = work {
            work();
            true
        } else {
            false
        }
    }

    fn run_one(&self) {
        assert!(self.run_next(), "expected a queued job");
    }

    fn drop_next_job(&self) {
        self.drop_next.store(true, Ordering::SeqCst);
    }
}

impl SpawnJobs for QueueJobs {
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        if self.drop_next.swap(false, Ordering::SeqCst) {
            drop(work);
            return;
        }
        lock(&self.queue).push_back(work);
    }
}

struct FakePrompts {
    paths: Mutex<VecDeque<Result<Option<Vec<PathBuf>>, String>>>,
    new_paths: Mutex<VecDeque<Result<Option<PathBuf>, String>>>,
    folders: Mutex<VecDeque<Result<Option<PathBuf>, String>>>,
    path_calls: Mutex<Vec<String>>,
    new_calls: Mutex<Vec<(String, Option<String>)>>,
    folder_calls: Mutex<Vec<String>>,
}

impl FakePrompts {
    fn new() -> Self {
        Self {
            paths: Mutex::new(VecDeque::new()),
            new_paths: Mutex::new(VecDeque::new()),
            folders: Mutex::new(VecDeque::new()),
            path_calls: Mutex::new(Vec::new()),
            new_calls: Mutex::new(Vec::new()),
            folder_calls: Mutex::new(Vec::new()),
        }
    }

    fn push_paths(&self, result: Result<Option<Vec<PathBuf>>, String>) {
        lock(&self.paths).push_back(result);
    }

    fn push_new_path(&self, result: Result<Option<PathBuf>, String>) {
        lock(&self.new_paths).push_back(result);
    }

    fn push_folder(&self, result: Result<Option<PathBuf>, String>) {
        lock(&self.folders).push_back(result);
    }

    fn path_call_count(&self) -> usize {
        lock(&self.path_calls).len()
    }

    fn new_path_calls(&self) -> Vec<(String, Option<String>)> {
        lock(&self.new_calls).clone()
    }
}

impl PromptPaths for FakePrompts {
    fn prompt_for_paths(
        &self,
        _cx: &App,
        title: &str,
        _directory: &Path,
    ) -> BoxFuture<'static, Result<Option<Vec<PathBuf>>, PromptError>> {
        lock(&self.path_calls).push(title.to_owned());
        let result = lock(&self.paths)
            .pop_front()
            .unwrap_or(Ok(None))
            .map_err(PromptError::new);
        Box::pin(async move { result })
    }

    fn prompt_for_new_path(
        &self,
        _cx: &App,
        prompt: NewPathPrompt<'_>,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        lock(&self.new_calls).push((
            prompt.title.to_owned(),
            prompt.suggested_name.map(str::to_owned),
        ));
        let result = lock(&self.new_paths)
            .pop_front()
            .unwrap_or(Ok(None))
            .map_err(PromptError::new);
        Box::pin(async move { result })
    }

    fn prompt_for_folder(
        &self,
        _cx: &App,
        title: &str,
        _directory: &Path,
    ) -> BoxFuture<'static, Result<Option<PathBuf>, PromptError>> {
        lock(&self.folder_calls).push(title.to_owned());
        let result = lock(&self.folders)
            .pop_front()
            .unwrap_or(Ok(None))
            .map_err(PromptError::new);
        Box::pin(async move { result })
    }
}

struct Clock {
    elapsed: Arc<Mutex<Duration>>,
    calls: Arc<std::sync::atomic::AtomicUsize>,
}

impl Clock {
    fn new() -> Self {
        Self {
            elapsed: Arc::new(Mutex::new(Duration::ZERO)),
            calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    fn advance(&self, amount: Duration) {
        *lock(&self.elapsed) += amount;
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn closure(&self) -> Arc<dyn Fn() -> Duration + Send + Sync> {
        let elapsed = Arc::clone(&self.elapsed);
        let calls = Arc::clone(&self.calls);
        Arc::new(move || {
            calls.fetch_add(1, Ordering::SeqCst);
            *lock(&elapsed)
        })
    }
}

#[derive(Default)]
struct RecordingSound {
    requests: Mutex<Vec<PlayRequest>>,
}

impl SoundPlayer for RecordingSound {
    fn play(&self, request: PlayRequest) {
        lock(&self.requests).push(request);
    }
}

struct Harness {
    fs: Arc<MemoryFs>,
    jobs: Arc<QueueJobs>,
    prompts: Arc<FakePrompts>,
    analysis: Arc<FakeAnalysis>,
    probe: Arc<FakeProbe>,
    shelf: Arc<FakeShelf>,
    opener: Arc<FakeOpener>,
    downloads: Arc<FakeDownloads>,
    play: Arc<FakePlay>,
    puzzles: Arc<FakePuzzles>,
    practice: Arc<FakePractice>,
    permission: Arc<NetworkPermission>,
    accounts: Arc<store_accounts::FakeAccounts>,
    online: Arc<store_online::FakeOnline>,
    sound: Arc<RecordingSound>,
    choices: Arc<MemoryStore>,
    databases: Arc<store_databases::FakeDatabases>,
    clock: Clock,
    dir: PathBuf,
    /// Later starts of the program hand over through this.
    starts: Mutex<Option<UnboundedSender<Launch>>>,
}

impl Harness {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "kf-ui-test-{}-{}",
            std::process::id(),
            unique_number()
        ));
        let shelf = Arc::new(FakeShelf::default());
        let fs = Arc::new(MemoryFs::default());
        Self {
            practice: Arc::new(FakePractice::new(Arc::clone(&fs))),
            fs,
            jobs: Arc::new(QueueJobs::default()),
            prompts: Arc::new(FakePrompts::new()),
            analysis: Arc::new(FakeAnalysis::default()),
            probe: Arc::new(FakeProbe::default()),
            shelf: Arc::clone(&shelf),
            opener: Arc::new(FakeOpener {
                shelf,
                roots: Mutex::new(Vec::new()),
                error: Mutex::new(None),
            }),
            downloads: FakeDownloads::new(),
            play: FakePlay::new(),
            puzzles: Arc::new(FakePuzzles::default()),
            permission: Arc::new(NetworkPermission::new(true)),
            accounts: Arc::default(),
            online: Arc::default(),
            sound: Arc::new(RecordingSound::default()),
            choices: Arc::new(MemoryStore::new()),
            databases: Arc::new(store_databases::FakeDatabases::default()),
            clock: Clock::new(),
            dir,
            starts: Mutex::default(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn restarted(&self) -> Self {
        let shelf = Arc::new(FakeShelf::default());
        Self {
            fs: Arc::clone(&self.fs),
            jobs: Arc::new(QueueJobs::default()),
            prompts: Arc::new(FakePrompts::new()),
            analysis: Arc::new(FakeAnalysis::default()),
            probe: Arc::new(FakeProbe::default()),
            shelf: Arc::clone(&shelf),
            opener: Arc::new(FakeOpener {
                shelf,
                roots: Mutex::new(Vec::new()),
                error: Mutex::new(None),
            }),
            downloads: FakeDownloads::new(),
            play: FakePlay::new(),
            puzzles: Arc::clone(&self.puzzles),
            practice: Arc::clone(&self.practice),
            permission: Arc::new(NetworkPermission::new(true)),
            accounts: Arc::clone(&self.accounts),
            online: Arc::default(),
            sound: Arc::new(RecordingSound::default()),
            choices: Arc::clone(&self.choices),
            databases: Arc::clone(&self.databases),
            clock: Clock::new(),
            dir: self.dir.clone(),
            starts: Mutex::default(),
        }
    }

    fn services(&self) -> Services {
        self.services_with(
            Arc::clone(&self.choices) as Arc<dyn ChoiceStore>,
            Launch::default(),
        )
    }

    fn services_with(&self, choices: Arc<dyn ChoiceStore>, launch: Launch) -> Services {
        let (starts, launches) = futures_channel::mpsc::unbounded();
        starts.unbounded_send(launch).expect("the first start");
        *lock(&self.starts) = Some(starts);
        Services {
            game: GamePorts {
                reader: Arc::clone(&self.fs) as Arc<dyn GameFileReader>,
                save_port: Arc::clone(&self.fs) as Arc<dyn SaveFilePort>,
                session_port: Arc::clone(&self.fs) as Arc<dyn SessionFilePort>,
                save_service: Arc::new(kingfisher_app::save_game::SaveService::new()),
                images: Arc::clone(&self.fs) as Arc<dyn SaveImagePort>,
                prompts: Arc::clone(&self.prompts) as Arc<dyn PromptPaths>,
                data_dir: self.dir.clone(),
            },
            analysis: AnalysisPorts {
                start: Arc::clone(&self.analysis) as Arc<dyn StartAnalysis>,
            },
            engines: EnginePorts {
                probe: Arc::clone(&self.probe) as Arc<dyn ProbeEngine>,
                downloads: Arc::clone(&self.downloads) as Arc<dyn DownloadEngines>,
                permission: Arc::clone(&self.permission),
                target: EngineTarget::new("linux", false).expect("target"),
            },
            reviews: ReviewPorts {
                create: Arc::new(|| panic!("window tests have no runtime for reviews")),
            },
            play: PlayPorts {
                runtime: Arc::clone(&self.play) as Arc<dyn PlayRuntime>,
                today: Arc::new(|| "2026.12.30".to_owned()),
            },
            puzzles: PuzzlePorts {
                databases: Arc::clone(&self.puzzles)
                    as Arc<dyn kingfisher_app::solve_puzzles::PuzzleDatabasePort>,
                sessions: Arc::clone(&self.puzzles)
                    as Arc<dyn kingfisher_app::solve_puzzles::PuzzleSessionPort>,
                importer: Arc::clone(&self.puzzles)
                    as Arc<dyn kingfisher_app::import_puzzles::ImportPuzzlesPort>,
                lists: Arc::clone(&self.puzzles)
                    as Arc<dyn kingfisher_app::import_puzzles::PuzzleListPort>,
                runtime: Arc::clone(&self.puzzles)
                    as Arc<dyn super::start_environment::PuzzleRuntime>,
            },
            practice: PracticePorts {
                store: Arc::clone(&self.practice) as Arc<dyn PracticeStore>,
                now: self.practice.time(),
            },
            files: FilePorts {
                shelf: Arc::clone(&self.shelf) as Arc<dyn FileShelf>,
                opener: Arc::clone(&self.opener) as Arc<dyn OpenFileShelf>,
                root: self.dir.join("games"),
            },
            databases: DatabasePorts {
                catalog: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::browse_databases::DatabaseCatalogPort>,
                create: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::create_database::CreateDatabasePort>,
                import: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::import_games::ImportGamesPort>,
                export: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::export_games::ExportGamesPort>,
                insert: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::insert_game::InsertGamePort>,
                clean: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::clean_database::CleanDatabasePort>,
                export_target: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::export_games::ExportTargetPort>,
                find: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::find_games::FindGamesPort>,
                players: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::summarize_player::SummarizePlayerPort>,
                explore: Arc::clone(&self.databases)
                    as Arc<dyn kingfisher_app::explore_position::ExplorePositionPort>,
                folder: self.dir.join("databases"),
            },
            accounts: self.accounts.ports(),
            online: self.online.ports(),
            updates: self.online.releases(),
            workspace: WorkspacePorts {
                choices,
                jobs: Arc::clone(&self.jobs) as Arc<dyn SpawnJobs>,
                clock: self.clock.closure(),
                launches,
                startup_problems: Vec::new(),
            },
            sound: Arc::clone(&self.sound) as Arc<dyn SoundPlayer>,
        }
    }
}

fn unique_number() -> u64 {
    static NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NUMBER.fetch_add(1, Ordering::SeqCst)
}

fn settle(visual: &mut VisualTestContext, harness: &Harness) {
    loop {
        let mut ran = false;
        while harness.jobs.run_next() {
            ran = true;
            visual.run_until_parked();
        }
        visual.run_until_parked();
        if !ran && harness.jobs.pending() == 0 {
            break;
        }
    }
}

async fn open_workspace(
    cx: &mut TestAppContext,
    services: Services,
) -> (WindowHandle<Workspace>, VisualTestContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    cx.update(|cx| {
        Language::English.apply(cx);
    });
    let async_app = cx.to_async();
    let window = open_window(&async_app, services)
        .await
        .expect("the window opens");
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.activate_window();
        window.refresh();
    });
    visual.run_until_parked();
    (window, visual)
}

fn advance_ui(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    visual.run_until_parked();
}

fn pump_ui(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();
}

fn draw(visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

fn click_debug(visual: &mut VisualTestContext, id: &str) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    let id: &'static str = Box::leak(id.to_owned().into_boxed_str());
    let bounds = visual
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing bounds {id}"));
    visual.simulate_click(bounds.center(), Modifiers::none());
}

fn a11y(visual: &mut VisualTestContext) -> String {
    visual.update(|window, _| window.refresh());
    visual
        .update(|window, _| window.debug_a11y_tree_json())
        .unwrap_or_default()
}

fn workspace_click<T>(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    f: impl FnOnce(&mut Workspace, &mut gpui::Context<Workspace>) -> T,
) -> T {
    handle
        .update(visual, |ws, _window, cx| f(ws, cx))
        .expect("workspace open")
}

fn edit_glyph_with_keys(visual: &mut VisualTestContext) {
    visual.simulate_keystrokes("right 1");
}

fn prepare_single(harness: &Harness, name: &str) -> PathBuf {
    let path = harness.path(name);
    harness.fs.put(&path, PGN_GAME);
    path
}

async fn open_file_workspace(
    cx: &mut TestAppContext,
    harness: &Harness,
    path: PathBuf,
) -> (WindowHandle<Workspace>, VisualTestContext) {
    let launch = Launch {
        paths: vec![path],
        errors: Vec::new(),
        links: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, harness);
    draw(&mut visual);
    (handle, visual)
}

fn add_tab(visual: &mut VisualTestContext, harness: &Harness) {
    click_debug(visual, "tab-new");
    settle(visual, harness);
}

fn choose_chooser_row(visual: &mut VisualTestContext, index: usize) {
    let id: &'static str = Box::leak(format!("chooser-row-{index}").into_boxed_str());
    click_debug(visual, id);
    click_debug(visual, "chooser-open");
}

fn clear_problems(handle: &WindowHandle<Workspace>, visual: &mut VisualTestContext) {
    workspace_click(handle, visual, |ws, cx| {
        ws.problems.clear();
        cx.notify();
    });
}

fn click_run(visual: &mut VisualTestContext, harness: &Harness, id: &'static str) {
    click_debug(visual, id);
    harness.jobs.run_one();
    settle(visual, harness);
    draw(visual);
}

fn edit_active_tag(handle: &WindowHandle<Workspace>, visual: &mut VisualTestContext) {
    workspace_click(handle, visual, |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.apply_game_update(
            id,
            &mut |game| {
                drop(game.apply(kingfisher_domain::edit_tree::Edit::SetTag {
                    name: "Event".to_owned(),
                    value: "Draft".to_owned(),
                }));
            },
            cx,
        );
    });
}

fn set_ready_analysis_line(harness: &Harness) {
    let snapshot = harness.analysis.last_snapshot().expect("snapshot");
    let mut state = lock(&snapshot);
    let start = state.position.clone();
    let line = analyse_line(&start);
    if let Some(engine) = state.engines.first_mut() {
        engine.enabled = true;
        engine.status = EngineStatus::Finished;
        engine.lines = ShownLines::Ready {
            position: start,
            lines: vec![line],
        };
    }
}

fn session_bytes(
    harness: &Harness,
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
) -> Vec<u8> {
    harness.clock.advance(Duration::from_millis(400));
    workspace_click(handle, visual, |ws, cx| ws.tick(cx));
    pump_ui(visual);
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        pump_ui(visual);
    }
    harness.fs.session().expect("session written")
}

async fn session_after_edit(cx: &mut TestAppContext, harness: &Harness, path: &Path) -> Vec<u8> {
    let (handle, mut visual) = open_file_workspace(cx, harness, path.to_path_buf()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, harness);
    add_tab(&mut visual, harness);
    let root = handle.root(cx).expect("root");
    let file_id = root
        .read_with(cx, |ws, _| {
            ws.tabs.tabs().iter().find_map(|tab| {
                matches!(
                    tab.title(),
                    kingfisher_app::arrange_tabs::TabTitle::File { .. }
                )
                .then_some(tab.id())
            })
        })
        .expect("file tab");
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(file_id, cx)
    });
    pump_ui(&mut visual);
    session_bytes(harness, &handle, &mut visual)
}

fn seed_installed_engines(harness: &Harness, engines: &[(&str, &str)]) {
    let mut installed = InstalledEngines::default();
    for (path, name) in engines {
        installed
            .add(EngineBinary::new(*path), name)
            .expect("seed engine");
    }
    installed
        .save(harness.choices.as_ref())
        .expect("seed store");
}

fn open_empty_game(
    visual: &mut VisualTestContext,
    harness: &Harness,
    _handle: &WindowHandle<Workspace>,
) {
    draw(visual);
    click_debug(visual, "start-new-game");
    settle(visual, harness);
    draw(visual);
}

fn press_install(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    harness: &Harness,
) {
    workspace_click(handle, visual, |ws, cx| {
        if let Some(id) = ws.tabs.active() {
            ws.on_analysis_event(
                id,
                crate::analyse_position::AnalysisEvent::InstallEngine,
                cx,
            );
        }
    });
    pump_ui(visual);
    settle(visual, harness);
}

fn analyse_line(start: &Chess) -> SearchLine {
    let mut position = start.clone();
    let mut pv: Vec<Move> = Vec::new();
    for text in ["d2d4", "g8f6"] {
        let parsed: UciMove = text.parse().expect("uci");
        let mv = parsed.to_move(&position).expect("legal");
        let next = position.clone().play(mv).expect("play");
        pv.push(mv);
        position = next;
    }
    SearchLine {
        multipv: MultiPv::new(1).expect("multipv"),
        depth: 20,
        seldepth: 24,
        nodes: 1000,
        nps: 500,
        hashfull: 0,
        tbhits: 0,
        time: Duration::from_millis(100),
        score: Score::Centipawns(35),
        bound: ScoreBound::Exact,
        wdl: None,
        pv,
    }
}

fn queue_in_place_save(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    tab_id: kingfisher_app::arrange_tabs::TabId,
) {
    workspace_click(handle, visual, move |ws, cx| {
        ws.start_manual_save(
            super::SaveTask {
                tab_id,
                request: ws.build_in_place_request(tab_id).expect("request"),
                continuation: super::SaveContinuation::Manual,
            },
            cx,
        );
    });
}

struct FailWritesStore {
    inner: MemoryStore,
    fail: AtomicBool,
}

impl FailWritesStore {
    fn new() -> Self {
        Self {
            inner: MemoryStore::new(),
            fail: AtomicBool::new(true),
        }
    }

    fn allowing() -> Self {
        Self {
            inner: MemoryStore::new(),
            fail: AtomicBool::new(false),
        }
    }

    fn fail(&self) {
        self.fail.store(true, Ordering::SeqCst);
    }

    fn allow(&self) {
        self.fail.store(false, Ordering::SeqCst);
    }
}

impl ChoiceStore for FailWritesStore {
    fn read(&self, key: &str) -> Option<String> {
        self.inner.read(key)
    }

    fn write(&self, key: &str, json: &str) -> Result<(), StoreError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(StoreError::ReadOnly);
        }
        self.inner.write(key, json)
    }
}

fn assert_problem(problem: &crate::report_problem::Problem) {
    assert!(!problem.message.is_empty() && !problem.action.is_empty());
}

fn open_comment_and_type(visual: &mut VisualTestContext, text: &str) {
    visual.simulate_keystrokes("right d");
    visual.simulate_input(text);
    visual.run_until_parked();
}

fn game_pgn(
    handle: &WindowHandle<Workspace>,
    cx: &mut TestAppContext,
    tab_id: kingfisher_app::arrange_tabs::TabId,
) -> String {
    handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
            .map(|game| game.pgn())
            .unwrap_or_default()
    })
}
