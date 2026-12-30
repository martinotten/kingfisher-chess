use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::future::BoxFuture;
use gpui::{App, Modifiers, MouseButton, TestAppContext, VisualTestContext, WindowHandle};
use kingfisher_app::analyse_position::{
    AnalyseError, AnalysisSnapshot, EngineAnalysis, EngineConfig, EngineId, EngineStatus,
    PositionPath, ShownLines,
};
use kingfisher_app::locate_game::FileStamp;
use kingfisher_app::open_game::{FileBytes, GameFileReader, OpenGameError};
use kingfisher_app::remember_choice::{ChoiceStore, MemoryStore, StoreError};
use kingfisher_app::restore_session::{
    FileMeta, QuarantineReason, RestoreSessionError, SessionFilePort,
};
use kingfisher_app::run_engine::{MultiPv, ScoreBound, SearchLine};
use kingfisher_app::save_game::{
    PlanExpectation, ReadFile, SaveFilePort, SaveGameError, SavePlan, WrittenFile,
};
use kingfisher_domain::position_score::Score;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move, Position};

use super::start_environment::{
    Launch, NewPathPrompt, PromptError, PromptPaths, Services, SpawnJobs, StartAnalysis,
};
use super::{AnalysisControl, Workspace, open_window};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::translate_text::Language;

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

#[derive(Clone)]
struct Stored {
    bytes: Vec<u8>,
    stamp: FileStamp,
}

fn stamp_for(bytes: &[u8], nanos: Option<u64>) -> FileStamp {
    let mut sha = [0u8; 32];
    for (index, byte) in bytes.iter().enumerate() {
        let slot = index % 32;
        sha[slot] = sha[slot].wrapping_mul(31).wrapping_add(*byte);
    }
    sha[31] = sha[31].wrapping_add(bytes.len() as u8);
    FileStamp::new(bytes.len() as u64, nanos, sha)
}

struct MemState {
    files: BTreeMap<PathBuf, Stored>,
    dirs: HashSet<PathBuf>,
    read_only: HashSet<PathBuf>,
    session: Option<Vec<u8>>,
    backups: Vec<(PathBuf, Vec<u8>)>,
    clock: u64,
    fail_session_read: bool,
    fail_session_write: bool,
    fail_backup: bool,
    fail_meta: bool,
    fail_save_write: bool,
}

struct MemoryFs {
    state: Mutex<MemState>,
}

impl Default for MemoryFs {
    fn default() -> Self {
        Self {
            state: Mutex::new(MemState {
                files: BTreeMap::new(),
                dirs: HashSet::new(),
                read_only: HashSet::new(),
                session: None,
                backups: Vec::new(),
                clock: 1,
                fail_session_read: false,
                fail_session_write: false,
                fail_backup: false,
                fail_meta: false,
                fail_save_write: false,
            }),
        }
    }
}

impl MemoryFs {
    fn put(&self, path: &Path, text: &str) -> FileStamp {
        self.put_bytes(path, text.as_bytes())
    }

    fn put_bytes(&self, path: &Path, bytes: &[u8]) -> FileStamp {
        let mut state = lock(&self.state);
        state.clock += 1;
        let stamp = stamp_for(bytes, Some(state.clock));
        state.files.insert(
            path.to_path_buf(),
            Stored {
                bytes: bytes.to_vec(),
                stamp,
            },
        );
        stamp
    }

    fn bytes(&self, path: &Path) -> Option<Vec<u8>> {
        lock(&self.state)
            .files
            .get(path)
            .map(|file| file.bytes.clone())
    }

    fn text(&self, path: &Path) -> Option<String> {
        self.bytes(path)
            .and_then(|bytes| String::from_utf8(bytes).ok())
    }

    fn remove(&self, path: &Path) {
        lock(&self.state).files.remove(path);
    }

    fn add_dir(&self, path: &Path) {
        lock(&self.state).dirs.insert(path.to_path_buf());
    }

    fn set_read_only(&self, path: &Path) {
        lock(&self.state).read_only.insert(path.to_path_buf());
    }

    fn set_session(&self, bytes: &[u8]) {
        lock(&self.state).session = Some(bytes.to_vec());
    }

    fn session(&self) -> Option<Vec<u8>> {
        lock(&self.state).session.clone()
    }

    fn backups(&self) -> Vec<(PathBuf, Vec<u8>)> {
        lock(&self.state).backups.clone()
    }

    fn fail_session_read(&self, value: bool) {
        lock(&self.state).fail_session_read = value;
    }

    fn fail_session_write(&self, value: bool) {
        lock(&self.state).fail_session_write = value;
    }

    fn fail_backup(&self, value: bool) {
        lock(&self.state).fail_backup = value;
    }

    fn fail_meta(&self, value: bool) {
        lock(&self.state).fail_meta = value;
    }

    fn fail_save_write(&self, value: bool) {
        lock(&self.state).fail_save_write = value;
    }
}

impl GameFileReader for MemoryFs {
    fn read_file(&self, path: &Path) -> Result<FileBytes, OpenGameError> {
        let state = lock(&self.state);
        if state.dirs.contains(path) {
            return Err(OpenGameError::IsDirectory(path.to_path_buf()));
        }
        let Some(file) = state.files.get(path) else {
            return Err(OpenGameError::NotFound(path.to_path_buf()));
        };
        Ok(FileBytes {
            path: path.to_path_buf(),
            bytes: file.bytes.clone(),
            stamp: file.stamp,
        })
    }

    fn is_file(&self, path: &Path) -> bool {
        lock(&self.state).files.contains_key(path)
    }
}

impl SaveFilePort for MemoryFs {
    fn read_file(&self, path: &Path) -> Result<Option<ReadFile>, SaveGameError> {
        let state = lock(&self.state);
        if state.dirs.contains(path) {
            return Err(SaveGameError::Io {
                path: path.to_path_buf(),
                source: std::io::Error::other("directory"),
            });
        }
        Ok(state.files.get(path).map(|file| ReadFile {
            bytes: file.bytes.clone(),
            stamp: file.stamp,
        }))
    }

    fn write_file(&self, plan: &SavePlan) -> Result<WrittenFile, SaveGameError> {
        let mut state = lock(&self.state);
        if state.fail_save_write {
            return Err(SaveGameError::Io {
                path: plan.path.clone(),
                source: std::io::Error::other("disk full"),
            });
        }
        if state.read_only.contains(&plan.path) {
            return Err(SaveGameError::ReadOnly(plan.path.clone()));
        }
        let existing = state.files.get(&plan.path);
        match &plan.expectation {
            PlanExpectation::CreateNew => {
                if existing.is_some() {
                    return Err(SaveGameError::AlreadyExists(plan.path.clone()));
                }
            }
            PlanExpectation::Replace { expected } => match existing {
                Some(file) if file.stamp.has_same_content(expected) => {}
                _ => return Err(SaveGameError::ChangedElsewhere(plan.path.clone())),
            },
        }
        state.clock += 1;
        let stamp = stamp_for(&plan.bytes, Some(state.clock));
        state.files.insert(
            plan.path.clone(),
            Stored {
                bytes: plan.bytes.clone(),
                stamp,
            },
        );
        Ok(WrittenFile {
            path: plan.path.clone(),
            stamp,
        })
    }
}

fn session_io(path: &Path, message: &str) -> RestoreSessionError {
    RestoreSessionError::Io {
        path: path.to_path_buf(),
        source: std::io::Error::other(message),
    }
}

impl SessionFilePort for MemoryFs {
    fn read_session(&self) -> Result<Option<Vec<u8>>, RestoreSessionError> {
        let state = lock(&self.state);
        if state.fail_session_read {
            return Err(session_io(Path::new("tabs.json"), "read failed"));
        }
        Ok(state.session.clone())
    }

    fn quarantine_session(&self, reason: QuarantineReason) -> Result<PathBuf, RestoreSessionError> {
        let mut state = lock(&self.state);
        if state.fail_backup {
            return Err(RestoreSessionError::Backup {
                path: PathBuf::from("tabs.json"),
                source: std::io::Error::other("backup failed"),
            });
        }
        let suffix = match reason {
            QuarantineReason::Unreadable => "unreadable",
            QuarantineReason::NewerVersion { version } => {
                return Ok(backup_name(&mut state, &format!("newer-v{version}")));
            }
        };
        Ok(backup_name(&mut state, suffix))
    }

    fn write_session(&self, bytes: &[u8]) -> Result<(), RestoreSessionError> {
        let mut state = lock(&self.state);
        if state.fail_session_write {
            return Err(session_io(Path::new("tabs.json"), "write failed"));
        }
        state.session = Some(bytes.to_vec());
        Ok(())
    }

    fn file_meta(&self, path: &Path) -> Result<Option<FileMeta>, RestoreSessionError> {
        let state = lock(&self.state);
        if state.fail_meta || state.dirs.contains(path) {
            return Err(session_io(path, "meta failed"));
        }
        Ok(state.files.get(path).map(|file| FileMeta {
            len: file.stamp.len(),
            modified_nanos: file.stamp.modified_nanos(),
        }))
    }

    fn file_stamp(&self, path: &Path) -> Result<Option<FileStamp>, RestoreSessionError> {
        let state = lock(&self.state);
        if state.fail_meta || state.dirs.contains(path) {
            return Err(session_io(path, "stamp failed"));
        }
        Ok(state.files.get(path).map(|file| file.stamp))
    }
}

fn backup_name(state: &mut MemState, suffix: &str) -> PathBuf {
    let bytes = state.session.take().unwrap_or_default();
    let path = PathBuf::from(format!("tabs.json.{suffix}"));
    state.backups.push((path.clone(), bytes));
    path
}

#[derive(Default)]
struct QueueJobs {
    queue: Mutex<VecDeque<Box<dyn FnOnce() + Send>>>,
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
}

impl SpawnJobs for QueueJobs {
    fn spawn_blocking(&self, _key: u64, work: Box<dyn FnOnce() + Send + 'static>) {
        lock(&self.queue).push_back(work);
    }
}

struct FakePrompts {
    paths: Mutex<VecDeque<Result<Option<Vec<PathBuf>>, String>>>,
    new_paths: Mutex<VecDeque<Result<Option<PathBuf>, String>>>,
    path_calls: Mutex<Vec<String>>,
    new_calls: Mutex<Vec<(String, Option<String>)>>,
}

impl FakePrompts {
    fn new() -> Self {
        Self {
            paths: Mutex::new(VecDeque::new()),
            new_paths: Mutex::new(VecDeque::new()),
            path_calls: Mutex::new(Vec::new()),
            new_calls: Mutex::new(Vec::new()),
        }
    }

    fn push_paths(&self, result: Result<Option<Vec<PathBuf>>, String>) {
        lock(&self.paths).push_back(result);
    }

    fn push_new_path(&self, result: Result<Option<PathBuf>, String>) {
        lock(&self.new_paths).push_back(result);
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
}

struct FakeControl {
    snapshot: Arc<Mutex<AnalysisSnapshot>>,
    configs: Vec<EngineConfig>,
    drops: Arc<std::sync::atomic::AtomicUsize>,
}

impl Drop for FakeControl {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

impl AnalysisControl for FakeControl {
    fn snapshot(&self) -> AnalysisSnapshot {
        lock(&self.snapshot).clone()
    }

    fn configurations(&self) -> Vec<EngineConfig> {
        self.configs.clone()
    }

    fn navigate(&self, position: PositionPath) {
        let mut state = lock(&self.snapshot);
        let shown = position.position().clone();
        state.position = shown.clone();
        for engine in &mut state.engines {
            engine.lines = ShownLines::Empty {
                position: shown.clone(),
            };
        }
    }

    fn set_engine_enabled(&self, engine: &EngineId, enabled: bool) -> Result<(), AnalyseError> {
        let mut state = lock(&self.snapshot);
        if let Some(item) = state.engines.iter_mut().find(|item| &item.id == engine) {
            item.enabled = enabled;
            item.status = if enabled {
                EngineStatus::Finished
            } else {
                EngineStatus::Off
            };
            return Ok(());
        }
        Err(AnalyseError::UnknownEngine(engine.clone()))
    }

    fn changed(&self) -> BoxFuture<'_, ()> {
        Box::pin(async { std::future::pending::<()>().await })
    }
}

struct FakeAnalysis {
    starts: Mutex<Vec<(PositionPath, Vec<EngineConfig>)>>,
    snapshots: Mutex<Vec<Arc<Mutex<AnalysisSnapshot>>>>,
    drops: Arc<std::sync::atomic::AtomicUsize>,
    fail: AtomicBool,
}

impl Default for FakeAnalysis {
    fn default() -> Self {
        Self {
            starts: Mutex::new(Vec::new()),
            snapshots: Mutex::new(Vec::new()),
            drops: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            fail: AtomicBool::new(false),
        }
    }
}

impl FakeAnalysis {
    fn starts(&self) -> usize {
        lock(&self.starts).len()
    }

    fn last_snapshot(&self) -> Option<Arc<Mutex<AnalysisSnapshot>>> {
        lock(&self.snapshots).last().cloned()
    }

    fn last_engine_ids(&self) -> Vec<EngineId> {
        lock(&self.starts)
            .last()
            .map(|(_, configs)| configs.iter().map(|config| config.id.clone()).collect())
            .unwrap_or_default()
    }

    fn drop_count(&self) -> usize {
        self.drops.load(Ordering::SeqCst)
    }

    fn set_fail(&self, value: bool) {
        self.fail.store(value, Ordering::SeqCst);
    }
}

impl StartAnalysis for FakeAnalysis {
    fn start(
        &self,
        position: PositionPath,
        engines: Vec<EngineConfig>,
    ) -> Result<Box<dyn AnalysisControl>, AnalyseError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(AnalyseError::DuplicateEngine(EngineId::new("broken")));
        }
        let shown = position.position().clone();
        let analyses: Vec<EngineAnalysis> = engines
            .iter()
            .map(|config| EngineAnalysis {
                id: config.id.clone(),
                settings: config.settings.clone(),
                enabled: false,
                status: EngineStatus::Off,
                lines: ShownLines::Empty {
                    position: shown.clone(),
                },
            })
            .collect();
        let snapshot = Arc::new(Mutex::new(AnalysisSnapshot {
            position: position.position().clone(),
            allowed: true,
            engines: analyses,
        }));
        lock(&self.starts).push((position, engines.clone()));
        lock(&self.snapshots).push(Arc::clone(&snapshot));
        Ok(Box::new(FakeControl {
            snapshot,
            configs: engines,
            drops: Arc::clone(&self.drops),
        }))
    }
}

struct Clock {
    elapsed: Arc<Mutex<Duration>>,
}

impl Clock {
    fn new() -> Self {
        Self {
            elapsed: Arc::new(Mutex::new(Duration::ZERO)),
        }
    }

    fn advance(&self, amount: Duration) {
        *lock(&self.elapsed) += amount;
    }

    fn closure(&self) -> Arc<dyn Fn() -> Duration + Send + Sync> {
        let elapsed = Arc::clone(&self.elapsed);
        Arc::new(move || *lock(&elapsed))
    }
}

struct Harness {
    fs: Arc<MemoryFs>,
    jobs: Arc<QueueJobs>,
    prompts: Arc<FakePrompts>,
    analysis: Arc<FakeAnalysis>,
    choices: Arc<MemoryStore>,
    clock: Clock,
    dir: PathBuf,
}

impl Harness {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "kf-ui-test-{}-{}",
            std::process::id(),
            unique_number()
        ));
        Self {
            fs: Arc::new(MemoryFs::default()),
            jobs: Arc::new(QueueJobs::default()),
            prompts: Arc::new(FakePrompts::new()),
            analysis: Arc::new(FakeAnalysis::default()),
            choices: Arc::new(MemoryStore::new()),
            clock: Clock::new(),
            dir,
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn restarted(&self) -> Self {
        Self {
            fs: Arc::clone(&self.fs),
            jobs: Arc::new(QueueJobs::default()),
            prompts: Arc::new(FakePrompts::new()),
            analysis: Arc::new(FakeAnalysis::default()),
            choices: Arc::clone(&self.choices),
            clock: Clock::new(),
            dir: self.dir.clone(),
        }
    }

    fn services(&self) -> Services {
        self.services_with(
            Arc::clone(&self.choices) as Arc<dyn ChoiceStore>,
            Launch::default(),
        )
    }

    fn services_with(&self, choices: Arc<dyn ChoiceStore>, launch: Launch) -> Services {
        Services {
            reader: Arc::clone(&self.fs) as Arc<dyn GameFileReader>,
            save_port: Arc::clone(&self.fs) as Arc<dyn SaveFilePort>,
            session_port: Arc::clone(&self.fs) as Arc<dyn SessionFilePort>,
            choices,
            jobs: Arc::clone(&self.jobs) as Arc<dyn SpawnJobs>,
            prompts: Arc::clone(&self.prompts) as Arc<dyn PromptPaths>,
            analysis: Arc::clone(&self.analysis) as Arc<dyn StartAnalysis>,
            clock: self.clock.closure(),
            save_service: Arc::new(kingfisher_app::save_game::SaveService::new()),
            data_dir: self.dir.clone(),
            launch,
            startup_problems: Vec::new(),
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

fn click_debug(visual: &mut VisualTestContext, id: &'static str) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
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

#[gpui::test]
async fn opens_window_with_start_tab_and_toolbar(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace").is_some());
    assert!(visual.debug_bounds("tab-bar").is_some());
    assert!(visual.debug_bounds("start-page").is_some());
    assert!(visual.debug_bounds("workspace-toolbar").is_some());
    assert!(visual.debug_bounds("start-new-game").is_some());
    assert!(visual.debug_bounds("start-open-file").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Kingfisher"));
    let root = handle.root(cx).expect("root handle");
    let tab_count = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(tab_count, 1);
}

#[gpui::test]
async fn new_game_opens_a_game_tab_with_editable_board(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    assert!(visual.debug_bounds("analysis-view").is_some());
    let root = handle.root(cx).expect("root");
    let len = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(len, 2);
    let title = root.read_with(cx, |ws, _| ws.tabs.active_tab().map(|tab| tab.title()));
    assert!(matches!(
        title,
        Some(kingfisher_app::arrange_tabs::TabTitle::NewGame)
    ));
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    let len = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(len, 3);
}

#[gpui::test]
async fn opening_one_game_path_opens_it_and_tracks_recent(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("one.pgn");
    harness.fs.put(&path, PGN_ONE);
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    let root = handle.root(cx).expect("root");
    let tabs = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.title())
            .collect::<Vec<_>>()
    });
    assert!(tabs.len() >= 2);
    assert!(
        tabs.iter()
            .any(|title| matches!(title, kingfisher_app::arrange_tabs::TabTitle::File { .. }))
    );
    let recent = root.read_with(cx, |ws, _| ws.recent_entries.clone());
    assert_eq!(
        recent.first().map(|entry| entry.path.clone()),
        Some(path.clone())
    );
    let stored = harness.choices.read(kingfisher_app::open_game::RECENT_KEY);
    assert!(stored.is_some());
}

#[gpui::test]
async fn many_game_file_shows_a_virtualised_chooser_and_escape_cancels(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("many.pgn");
    let mut content = String::new();
    for index in 0..1000 {
        content.push_str(&format!(
            "[Event \"Game {index}\"]\n[White \"W{index}\"]\n[Black \"B{index}\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n\n"
        ));
    }
    harness.fs.put(&path, &content);
    harness.prompts.push_paths(Ok(Some(vec![path])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_some());
    assert!(visual.debug_bounds("chooser-row-0").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Choose a game"));
    assert!(tree.contains("W0") && tree.contains("B0"));
    assert!(!tree.contains("W999"));
    visual.simulate_keystrokes("escape");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_none());
    assert_eq!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.tabs.len()),
        1
    );
}

#[gpui::test]
async fn chooser_keyboard_opens_a_game_and_ctrl_o_asks_again(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("three.pgn");
    let content = format!("{PGN_ONE}\n{PGN_TWO}\n{PGN_ONE}");
    harness.fs.put(&path, &content);
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("down enter");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    let root = handle.root(cx).expect("root");
    let index = root.read_with(cx, |ws, _| {
        match ws.tabs.active_tab().map(|tab| tab.title()) {
            Some(kingfisher_app::arrange_tabs::TabTitle::File { index, .. }) => index,
            _ => 99,
        }
    });
    assert_eq!(index, 1);
    visual.simulate_keystrokes("ctrl-o");
    settle(&mut visual, &harness);
    assert_eq!(harness.prompts.path_call_count(), 2);
}

#[gpui::test]
async fn opening_an_already_open_file_activates_the_existing_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("one.pgn");
    harness.fs.put(&path, PGN_ONE);
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let first_len = root.read_with(cx, |ws, _| ws.tabs.len());
    let first_active = root.read_with(cx, |ws, _| ws.tabs.active().map(|id| id.get()));
    click_debug(&mut visual, "tab-new");
    settle(&mut visual, &harness);
    let second_len = root.read_with(cx, |ws, _| ws.tabs.len());
    assert_eq!(second_len, first_len + 1);
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    click_debug(&mut visual, "toolbar-open");
    settle(&mut visual, &harness);
    let len = root.read_with(cx, |ws, _| ws.tabs.len());
    let active = root.read_with(cx, |ws, _| ws.tabs.active().map(|id| id.get()));
    assert_eq!(len, second_len);
    assert_eq!(active, first_active);
}

#[gpui::test]
async fn dropped_files_filter_and_open_and_bad_paths_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("one.pgn");
    harness.fs.put(&path, PGN_ONE);
    let skipped = harness.path("notes.txt");
    harness.fs.put(&skipped, "not pgn");
    let dir = harness.path("folder.pgn");
    harness.fs.add_dir(&dir);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    // The root handles drops through on_drop; deliver the drop payload.
    let paths = gpui::ExternalPaths(
        [path.clone(), skipped.clone(), dir.clone()]
            .into_iter()
            .collect(),
    );
    let root = handle.root(cx).expect("root");
    root.update(cx, |ws, cx| ws.on_drop(&paths, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let tree = a11y(&mut visual);
    assert!(
        tree.contains("folder.pgn")
            || tree.contains("Der Pfad ist ein Ordner")
            || tree.contains("directory")
    );
    click_debug(&mut visual, "workspace-problem-dismiss");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let titles = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.title())
            .collect::<Vec<_>>()
    });
    assert!(titles.iter().all(|title| {
        !matches!(title, kingfisher_app::arrange_tabs::TabTitle::File { path, .. } if path == &skipped)
    }));
    let problem = handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, _| ws.problems.len());
    assert_eq!(problem, 0);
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

async fn open_two_games_of_same_file(
    cx: &mut TestAppContext,
    harness: &Harness,
    path: &Path,
) -> (
    WindowHandle<Workspace>,
    VisualTestContext,
    kingfisher_app::arrange_tabs::TabId,
    kingfisher_app::arrange_tabs::TabId,
) {
    harness
        .prompts
        .push_paths(Ok(Some(vec![path.to_path_buf()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, harness);
    click_debug(&mut visual, "chooser-row-0");
    settle(&mut visual, harness);
    let first = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("first")
    });
    harness
        .prompts
        .push_paths(Ok(Some(vec![path.to_path_buf()])));
    click_debug(&mut visual, "toolbar-open");
    settle(&mut visual, harness);
    draw(&mut visual);
    click_debug(&mut visual, "chooser-row-1");
    settle(&mut visual, harness);
    let second = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("second")
    });
    draw(&mut visual);
    (handle, visual, first, second)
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

fn edit_active_comment(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    text: &str,
) {
    let text = text.to_owned();
    workspace_click(handle, visual, move |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.apply_game_update(
            id,
            &mut |game| {
                let node = game.tree().root();
                let child = game
                    .tree()
                    .children(node)
                    .and_then(|c| c.first().copied())
                    .unwrap_or(node);
                drop(game.apply(kingfisher_domain::edit_tree::Edit::SetComment {
                    node: child,
                    text: text.clone(),
                }));
            },
            cx,
        );
    });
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

#[gpui::test]
async fn save_writes_changed_game_back_to_its_file_and_clears_mark(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "save.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    draw(&mut visual);
    let tree = a11y(&mut visual);
    assert!(tree.contains("•"));
    assert!(harness.fs.text(&path).unwrap().contains("e4"));
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    let written = harness.fs.text(&path).unwrap();
    assert!(written.contains("{") || written.contains("$3") || written.contains("!!"));
    let root = handle.root(cx).expect("root");
    let unsaved = root.read_with(cx, |ws, _| {
        ws.tabs.active_tab().map(|tab| tab.content().is_unsaved())
    });
    assert_eq!(unsaved, Some(false));
    // Ctrl+S with nothing changed still runs a clean save.
    visual.simulate_keystrokes("ctrl-s");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
}

#[gpui::test]
async fn save_as_cancels_and_reports_prompt_errors(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    harness.prompts.push_new_path(Ok(None));
    click_debug(&mut visual, "toolbar-save-as");
    settle(&mut visual, &harness);
    assert_eq!(harness.prompts.new_path_calls().len(), 1);
    assert_eq!(
        harness.prompts.new_path_calls()[0].1.as_deref(),
        Some("game.pgn")
    );
    harness
        .prompts
        .push_new_path(Err("dialog broke".to_owned()));
    click_debug(&mut visual, "toolbar-save-as");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn save_as_writes_a_new_file_and_asks_to_replace_on_existing_target(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    let destination = harness.path("new.pgn");
    harness.prompts.push_new_path(Ok(Some(destination.clone())));
    click_debug(&mut visual, "toolbar-save-as");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&destination));
    let root = handle.root(cx).expect("root");
    let title = root.read_with(cx, |ws, _| ws.tabs.active_tab().map(|tab| tab.title()));
    assert!(matches!(
        title,
        Some(kingfisher_app::arrange_tabs::TabTitle::File { path, .. }) if path == destination
    ));
    harness.prompts.push_new_path(Ok(Some(destination)));
    visual.simulate_keystrokes("ctrl-shift-s");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-replace");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    let unsaved = root.read_with(cx, |ws, _| {
        ws.tabs.active_tab().map(|tab| tab.content().is_unsaved())
    });
    assert_eq!(unsaved, Some(false));
}

#[gpui::test]
async fn changed_elsewhere_can_cancel_or_reload_from_disk(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "changed.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, PGN_TWO);
    click_run(&mut visual, &harness, "toolbar-save");
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Overwrite") || tree.contains("changed"));
    visual.simulate_keystrokes("escape");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_none());
    click_run(&mut visual, &harness, "toolbar-save");
    click_run(&mut visual, &harness, "dialog-choice-reload");
    let pgn = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| game.pgn())
    });
    assert!(pgn.unwrap_or_default().contains("Carol"));
}

#[gpui::test]
async fn changed_elsewhere_overwrite_preserves_other_games(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "overwrite.pgn");
    let (_handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, &format!("{PGN_TWO}\n{PGN_ONE}"));
    click_run(&mut visual, &harness, "toolbar-save");
    click_run(&mut visual, &harness, "dialog-choice-overwrite");
    let final_text = harness.fs.text(&path).unwrap();
    assert!(final_text.contains("Carol"));
    assert!(final_text.contains("Alice"));
}

#[gpui::test]
async fn read_only_file_offers_save_as_and_encoding_errors_offer_choices(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "readonly.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.set_read_only(&path);
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let new_path = harness.path("saved-elsewhere.pgn");
    harness.prompts.push_new_path(Ok(Some(new_path.clone())));
    click_debug(&mut visual, "dialog-choice-save_as");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&new_path));
    let root = handle.root(cx).expect("root");
    let title = root.read_with(cx, |ws, _| ws.tabs.active_tab().map(|tab| tab.title()));
    assert!(matches!(
        title,
        Some(kingfisher_app::arrange_tabs::TabTitle::File { path, .. }) if path == new_path
    ));
}

#[gpui::test]
async fn unrepresentable_character_can_convert_the_file_to_utf8(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("latin1.pgn");
    let latin1 = b"[Event \"Old\"]\n[White \"Ren\xe9\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n";
    harness.fs.put_bytes(&path, latin1);
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_active_comment(&handle, &mut visual, "smile \u{1f600}");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_run(&mut visual, &harness, "toolbar-save");
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_run(&mut visual, &harness, "dialog-choice-convert_utf8");
    let written = harness.fs.bytes(&path).expect("file rewritten");
    assert!(
        String::from_utf8(written)
            .unwrap_or_default()
            .contains("\u{1f600}")
    );
}

#[gpui::test]
async fn utf16_file_changes_offer_save_as(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "utf16.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let utf16: Vec<u8> = [0xff, 0xfe]
        .into_iter()
        .chain(PGN_GAME.encode_utf16().flat_map(|unit| unit.to_le_bytes()))
        .collect();
    harness.fs.put_bytes(&path, &utf16);
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let new_path = harness.path("utf8.pgn");
    harness.prompts.push_new_path(Ok(Some(new_path.clone())));
    click_debug(&mut visual, "dialog-choice-save_as");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&new_path));
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.dialog.is_none()));
}

#[gpui::test]
async fn closing_unsaved_tab_can_cancel_or_discard_once(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "close.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let tab_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_some()));
    let before = harness.fs.text(&path).unwrap();
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    click_debug(&mut visual, "dialog-choice-discard");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_none()));
    assert_eq!(harness.fs.text(&path).unwrap(), before);
}

#[gpui::test]
async fn closing_unsaved_file_or_new_tab_saves_then_closes(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "close-save.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let saved_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-save");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(saved_id).is_none()));
    add_tab(&mut visual, &harness);
    edit_active_tag(&handle, &mut visual);
    advance_ui(&mut visual);
    let new_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    assert!(root.read_with(cx, |ws, _| {
        ws.tabs
            .tab(new_id)
            .is_some_and(|t| t.content().is_unsaved())
    }));
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    draw(&mut visual);
    let destination = harness.path("closed-new.pgn");
    harness.prompts.push_new_path(Ok(Some(destination.clone())));
    click_debug(&mut visual, "dialog-choice-save");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(new_id).is_none()));
    assert!(harness.fs.is_file(&destination));
    let _ = path;
}

#[gpui::test]
async fn close_while_saving_waits_and_then_closes_the_written_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "pending-save.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    let tab_id = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() > 0);
    visual.simulate_keystrokes("ctrl-w");
    pump_ui(&mut visual);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_some()));
    harness.jobs.run_one();
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(tab_id).is_none()));
    assert!(!harness.fs.text(&path).unwrap().is_empty());
}

#[gpui::test]
async fn two_tabs_of_one_file_save_back_to_back_without_losing_either(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("both.pgn");
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    let (handle, mut visual, first_tab, second_tab) =
        open_two_games_of_same_file(cx, &harness, &path).await;
    let root = handle.root(cx).expect("root");
    assert_ne!(first_tab, second_tab);
    edit_active_comment(&handle, &mut visual, "second edit");
    advance_ui(&mut visual);
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(first_tab, cx)
    });
    pump_ui(&mut visual);
    edit_active_comment(&handle, &mut visual, "first edit");
    advance_ui(&mut visual);
    queue_in_place_save(&handle, &mut visual, first_tab);
    queue_in_place_save(&handle, &mut visual, second_tab);
    pump_ui(&mut visual);
    assert_eq!(harness.jobs.pending(), 2);
    harness.jobs.run_next();
    harness.jobs.run_next();
    settle(&mut visual, &harness);
    let text = harness.fs.text(&path).unwrap();
    assert!(text.contains("first edit"));
    assert!(text.contains("second edit"));
    let unsaved: Vec<bool> = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.content().is_unsaved())
            .collect()
    });
    assert!(unsaved.iter().all(|value| !value));
}

#[gpui::test]
async fn quitting_asks_once_and_handles_save_discard_cancel_and_pending_saves(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "quit.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    // Window close asks and can be cancelled.
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-cancel");
    settle(&mut visual, &harness);
    // Saving in flight defers quit until the save finishes, then flushes the session.
    visual.simulate_keystrokes("ctrl-s");
    pump_ui(&mut visual);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    assert!(!cx.windows().is_empty());
    harness.jobs.run_one();
    pump_ui(&mut visual);
    // The save succeeded; quit now flushes the session in another job.
    assert!(harness.jobs.pending() > 0);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
    assert!(harness.fs.session().is_some());
    let _ = handle;
}

#[gpui::test]
async fn quit_discard_all_closes_changed_tabs_and_flushes(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "discard.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (_handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-discard_all");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn quit_save_all_writes_each_changed_file_then_closes(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "saveall.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (_handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    assert!(!visual.simulate_close());
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-save_all");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    // Either a second save or the quit flush is queued next.
    while harness.jobs.pending() > 0 {
        harness.jobs.run_one();
        settle(&mut visual, &harness);
    }
    assert_eq!(cx.windows().len(), 0);
    assert!(harness.fs.text(&path).unwrap().contains("e4"));
}

#[gpui::test]
async fn auto_save_writes_after_debounce(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "auto.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    let before = harness.fs.text(&path).unwrap();
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() > 0);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_ne!(harness.fs.text(&path).unwrap(), before);
}

#[gpui::test]
async fn auto_save_setting_can_be_disabled_and_enabled_again(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "autosetting.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-auto-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(
        harness
            .choices
            .read(kingfisher_app::save_game::AUTO_SAVE_KEY)
            .as_deref(),
        Some("false")
    );
    let root = handle.root(cx).expect("root");
    assert!(!root.read_with(cx, |ws, _| ws.auto_save_setting.enabled));
    let before = harness.fs.text(&path).unwrap();
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(2000));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    settle(&mut visual, &harness);
    assert_eq!(harness.fs.text(&path).unwrap(), before);
    click_debug(&mut visual, "toolbar-auto-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert_eq!(
        harness
            .choices
            .read(kingfisher_app::save_game::AUTO_SAVE_KEY)
            .as_deref(),
        Some("true")
    );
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

#[gpui::test]
async fn session_restores_tabs_selection_and_unsaved_work_after_restart(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "restore.pgn");
    let bytes = session_after_edit(cx, &harness, &path).await;
    let restarted = harness.restarted();
    let (handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    let titles = root.read_with(cx, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.title())
            .collect::<Vec<_>>()
    });
    assert!(titles.len() >= 3);
    let active_file = root.read_with(cx, |ws, _| {
        ws.tabs.active_tab().is_some_and(|tab| {
            matches!(
                tab.title(),
                kingfisher_app::arrange_tabs::TabTitle::File { .. }
            )
        })
    });
    assert!(active_file);
    let restored = root.read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| {
                (
                    game.selected_path(),
                    game.is_unsaved(),
                    game.cached_pgn().as_str().contains("$3")
                        || game.cached_pgn().as_str().contains("!!"),
                )
            })
    });
    let (selected, unsaved, marked) = restored.expect("materialised game");
    assert_eq!(selected, vec![0]);
    assert!(unsaved);
    assert!(marked);
    assert!(!bytes.is_empty());
}

#[gpui::test]
async fn damaged_session_is_backed_up_and_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.set_session(b"not a session");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let backups = harness.fs.backups();
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].1, b"not a session");
    let root = handle.root(cx).expect("root");
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), 1);
    let problems = root.read_with(cx, |ws, _| ws.problems.clone());
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("tabs.json.unreadable"))
    );
}

#[gpui::test]
async fn newer_session_is_backed_up_and_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.set_session(br#"{"version":99,"tabs":[]}"#);
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let backups = harness.fs.backups();
    assert_eq!(backups.len(), 1);
    assert!(backups[0].0.to_string_lossy().contains("newer-v99"));
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.problems.iter().any(|p| p.message.contains("99"))
    }));
}

#[gpui::test]
async fn damaged_session_backup_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.set_session(b"not a session");
    harness.fs.fail_backup(true);
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let problems = _handle
        .root(cx)
        .expect("root")
        .read_with(cx, |ws, _| ws.problems.clone());
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("session") || p.message.contains("Sitzung"))
    );
}

#[gpui::test]
async fn unreadable_file_metadata_reports_a_file_issue(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "meta.pgn");
    let bytes = session_after_edit(cx, &harness, &path).await;
    assert!(!bytes.is_empty());
    harness.fs.fail_meta(true);
    let restarted = harness.restarted();
    let (handle, mut visual) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual, &restarted);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let message = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .map(|p| p.message.clone())
            .collect::<Vec<_>>()
            .join(" ")
    });
    assert!(message.contains("cannot be read") || message.contains("gelesen"));
}

#[gpui::test]
async fn session_write_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness.fs.fail_session_read(true);
    let path = prepare_single(&harness, "writefail.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.problems.iter().any(|p| {
        p.message.contains("could not be restored") || p.message.contains("session")
    })));
    clear_problems(&handle, &mut visual);
    harness.fs.fail_session_read(false);
    harness.fs.fail_session_write(true);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(400));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("could not be saved"))
    }));
}

#[gpui::test]
async fn quit_flush_failure_keeps_window_open_and_retries(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "flushfail.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    clear_problems(&handle, &mut visual);
    harness.fs.fail_session_write(true);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-discard_all");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    pump_ui(&mut visual);
    assert_eq!(cx.windows().len(), 1);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("could not be saved"))
    }));
    harness.fs.fail_session_write(false);
    assert!(!visual.simulate_close());
    pump_ui(&mut visual);
    harness.jobs.run_one();
    visual.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

#[gpui::test]
async fn restore_reports_file_problems_and_missing_files_for_pending_tabs(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "missing-later.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    session_bytes(&harness, &handle, &mut visual);
    harness.fs.remove(&path);
    let restarted = Harness {
        fs: Arc::clone(&harness.fs),
        jobs: Arc::new(QueueJobs::default()),
        prompts: Arc::new(FakePrompts::new()),
        analysis: Arc::new(FakeAnalysis::default()),
        choices: Arc::clone(&harness.choices),
        clock: Clock::new(),
        dir: harness.dir.clone(),
    };
    let (handle2, mut visual2) = open_workspace(cx, restarted.services()).await;
    settle(&mut visual2, &restarted);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("workspace-problem").is_some());
    let root2 = handle2.root(cx).expect("root2");
    assert!(root2.read_with(cx, |ws, _| ws.problems.iter().any(
        |p| p.message.contains("missing")
            || p.message.contains("fehlt")
            || p.message.contains("tabs.json")
    )));
    let len = root2.read_with(cx, |ws, _| ws.tabs.len());
    assert!(len >= 2);
    // Close decision for the missing file asks once with save/discard/cancel.
    workspace_click(&handle2, &mut visual2, |ws, cx| {
        if let Some(id) = ws.tabs.active() {
            ws.request_close_tab(id, Some(id), cx);
        }
    });
    settle(&mut visual2, &restarted);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("decision-dialog").is_some());
    let tree = a11y(&mut visual2);
    assert!(tree.contains("Discard") || tree.contains("Verwerfen"));
    visual2.simulate_keystrokes("escape");
    settle(&mut visual2, &restarted);
}

#[gpui::test]
async fn launch_messages_and_startup_problems_fill_the_notice_queue(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("missing.pgn");
    let mut services = harness.services_with(
        Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>,
        Launch {
            paths: vec![path.clone(), harness.path("extra.pgn")],
            errors: vec![OpenGameError::UnsupportedUrl(
                "https://example.com".to_owned(),
            )],
        },
    );
    services.startup_problems = vec![
        super::StartupProblem::ChoiceStoreUnavailable,
        super::StartupProblem::ChoiceFileMoved(PathBuf::from("choices.json.unreadable-1")),
        super::StartupProblem::ChoiceNewerFormat(7),
        super::StartupProblem::DataFolderUnavailable(PathBuf::from("/no/such/folder")),
    ];
    let path2 = harness.path("extra.pgn");
    harness.fs.put(&path2, PGN_TWO);
    let (_handle, mut visual) = open_workspace(cx, services).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let mut dismissed = 0;
    loop {
        draw(&mut visual);
        if visual.debug_bounds("workspace-problem-dismiss").is_none() {
            break;
        }
        click_debug(&mut visual, "workspace-problem-dismiss");
        settle(&mut visual, &harness);
        dismissed += 1;
        if dismissed > 10 {
            break;
        }
    }
    assert!(dismissed >= 5);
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

#[gpui::test]
async fn installing_an_engine_adds_it_to_the_stored_list_and_restarts_analysis(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    assert!(visual.debug_bounds("analysis-no-engines").is_some());
    let engine_path = PathBuf::from("/engines/stockfish");
    harness.prompts.push_paths(Ok(Some(vec![engine_path])));
    press_install(&handle, &mut visual, &harness);
    draw(&mut visual);
    assert_eq!(harness.analysis.starts(), 2);
    assert_eq!(
        harness.analysis.last_engine_ids(),
        vec![EngineId::new("stockfish")]
    );
    let stored = harness
        .choices
        .read(super::restore_session::ENGINES_KEY)
        .expect("stored");
    assert!(stored.contains("/engines/stockfish"));
    assert!(visual.debug_bounds("analysis-engine-stockfish").is_some());
    click_debug(&mut visual, "analysis-switch-stockfish");
    settle(&mut visual, &harness);
    let snap = harness.analysis.last_snapshot().expect("snapshot");
    assert!(lock(&snap).engines[0].enabled);
    draw(&mut visual);
    click_debug(&mut visual, "analysis-switch-stockfish");
    settle(&mut visual, &harness);
    assert!(!lock(&snap).engines[0].enabled);
}

#[gpui::test]
async fn installing_engines_deduplicates_and_reports_prompt_problems(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    let first = PathBuf::from("/engines/stockfish");
    harness.prompts.push_paths(Ok(Some(vec![first.clone()])));
    press_install(&handle, &mut visual, &harness);
    let starts_before = harness.analysis.starts();
    harness.prompts.push_paths(Ok(Some(vec![first])));
    press_install(&handle, &mut visual, &harness);
    assert_eq!(harness.analysis.starts(), starts_before);
    let second = PathBuf::from("/other/stockfish");
    harness
        .prompts
        .push_paths(Ok(Some(vec![second, PathBuf::new()])));
    press_install(&handle, &mut visual, &harness);
    let ids = harness.analysis.last_engine_ids();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    harness.prompts.push_paths(Err("no dialog".to_owned()));
    press_install(&handle, &mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    clear_problems(&handle, &mut visual);
    harness.prompts.push_paths(Ok(None));
    press_install(&handle, &mut visual, &harness);
    assert!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.problems.is_empty())
    );
}

#[gpui::test]
async fn stored_engines_are_loaded_and_an_invalid_list_is_reset_with_a_report(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    harness
        .choices
        .write(
            super::restore_session::ENGINES_KEY,
            r#"[{"path":"/engines/lc0","arguments":[]}]"#,
        )
        .expect("seed engine");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    assert_eq!(
        harness.analysis.last_engine_ids(),
        vec![EngineId::new("lc0")]
    );
    // Invalid JSON resets to the default and reports the reset.
    let harness2 = Harness::new();
    harness2
        .choices
        .write(super::restore_session::ENGINES_KEY, "\"broken\"")
        .expect("seed broken engine list");
    let (handle2, mut visual2) = open_workspace(cx, harness2.services()).await;
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("workspace-problem").is_some());
    let root2 = handle2.root(cx).expect("root2");
    assert!(root2.read_with(cx, |ws, _| ws.engines.is_empty()));
    assert!(root2.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("engine") || p.message.contains("Engine"))
    }));
}

fn analyse_line(start: &Chess) -> SearchLine {
    let mut position = start.clone();
    let mut pv: Vec<Move> = Vec::new();
    for text in ["e2e4", "e7e5"] {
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

#[gpui::test]
async fn clicking_an_analysis_line_plays_moves_updates_eval_and_arrows(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness
        .choices
        .write(
            super::restore_session::ENGINES_KEY,
            r#"[{"path":"/engines/stockfish","arguments":[]}]"#,
        )
        .expect("engine");
    let path = prepare_single(&harness, "analyse.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    set_ready_analysis_line(&harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.refresh_analysis(id, cx);
    });
    draw(&mut visual);
    assert!(visual.debug_bounds("eval-bar").is_some());
    let root = handle.root(cx).expect("root");
    let score = root.read_with(cx, |ws, _| {
        ws.active_analysis
            .as_ref()
            .and_then(|a| a.eval.read_with(cx, |bar, _| bar.score()))
    });
    assert_eq!(score, Some(Score::Centipawns(35)));
    click_debug(&mut visual, "analysis-token-stockfish-0-1");
    settle(&mut visual, &harness);
    let selected = root.read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| game.selected_path())
    });
    assert_eq!(selected, Some(vec![0, 0]));
}

#[gpui::test]
async fn unknown_analysis_engine_actions_return_errors(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    let result = workspace_click(&handle, &mut visual, |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.apply_analysis_action(
            id,
            &crate::analyse_position::AnalysisAction::SetEngineEnabled {
                engine: EngineId::new("absent"),
                enabled: true,
            },
            cx,
        )
    });
    assert!(result.is_err());
}

#[gpui::test]
async fn switching_tabs_or_closing_stops_the_analysis_and_start_failure_is_reported(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    assert_eq!(harness.analysis.starts(), 1);
    assert_eq!(harness.analysis.drop_count(), 0);
    // Switching to another tab drops the old analysis (and its engine control).
    click_debug(&mut visual, "tab-new");
    settle(&mut visual, &harness);
    assert_eq!(harness.analysis.starts(), 2);
    assert_eq!(harness.analysis.drop_count(), 1);
    // Closing during analysis start stops that analysis too.
    let root = handle.root(cx).expect("root");
    let active = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(active, Some(active), cx)
    });
    settle(&mut visual, &harness);
    assert_eq!(harness.analysis.drop_count(), 2);
    // A failing analysis start is shown as a problem notice.
    harness.analysis.set_fail(true);
    click_debug(&mut visual, "tab-new");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let problems = root.read_with(cx, |ws, _| ws.problems.clone());
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("Analysis could not start"))
    );
}

#[gpui::test]
async fn tab_bar_keyboard_switches_and_reorders_tabs(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for _ in 0..3 {
        add_tab(&mut visual, &harness);
    }
    let root = handle.root(cx).expect("root");
    let ids = tab_ids(&handle, cx);
    assert_eq!(ids.len(), 4);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(ids[3]));
    visual.simulate_keystrokes("ctrl-tab");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(ids[0]));
    visual.simulate_keystrokes("ctrl-shift-tab ctrl-2");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.active()), Some(ids[1]));
    visual.simulate_keystrokes("ctrl-shift-right");
    settle(&mut visual, &harness);
    assert_eq!(tab_ids(&handle, cx), vec![ids[0], ids[2], ids[1], ids[3]]);
    visual.simulate_keystrokes("ctrl-shift-left");
    settle(&mut visual, &harness);
    assert_eq!(tab_ids(&handle, cx), ids);
}

#[gpui::test]
async fn tab_bar_keyboard_closes_and_reopens_a_tab(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    for _ in 0..3 {
        add_tab(&mut visual, &harness);
    }
    let root = handle.root(cx).expect("root");
    let ids = tab_ids(&handle, cx);
    visual.simulate_keystrokes("ctrl-2 ctrl-w");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(ids[1]).is_none()));
    visual.simulate_keystrokes("ctrl-shift-t");
    settle(&mut visual, &harness);
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), 4);
    let reopened = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    assert_ne!(reopened, ids[1]);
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

fn tab_ids(
    handle: &WindowHandle<Workspace>,
    cx: &mut TestAppContext,
) -> Vec<kingfisher_app::arrange_tabs::TabId> {
    handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    })
}

#[gpui::test]
async fn tab_bar_mouse_close_middle_drag_and_scrolling(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    for _ in 0..3 {
        add_tab(&mut visual, &harness);
    }
    let ids: Vec<_> = root.read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    });
    draw(&mut visual);
    let close_id = format!("tab-close-{}", ids[0]);
    click_debug(&mut visual, Box::leak(close_id.into_boxed_str()));
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(ids[0]).is_none()));
    let victim = root
        .read_with(cx, |ws, _| ws.tabs.tabs().first().map(|tab| tab.id()))
        .expect("tab");
    draw(&mut visual);
    let bounds = visual
        .debug_bounds(Box::leak(format!("tab-{victim}").into_boxed_str()))
        .expect("tab bounds");
    visual.simulate_mouse_down(bounds.center(), MouseButton::Middle, Modifiers::none());
    visual.simulate_mouse_up(bounds.center(), MouseButton::Middle, Modifiers::none());
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| ws.tabs.tab(victim).is_none()));
    drag_first_tab_onto_second(&handle, &mut visual, cx, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("tab-strip").is_some());
    assert!(visual.debug_bounds("tab-new").is_some());
}

fn drag_first_tab_onto_second(
    handle: &WindowHandle<Workspace>,
    visual: &mut VisualTestContext,
    cx: &mut TestAppContext,
    harness: &Harness,
) {
    draw(visual);
    let ordered: Vec<_> = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    });
    let first = visual
        .debug_bounds(Box::leak(format!("tab-{}", ordered[0]).into_boxed_str()))
        .expect("first tab");
    let second = visual
        .debug_bounds(Box::leak(format!("tab-{}", ordered[1]).into_boxed_str()))
        .expect("second tab");
    visual.simulate_mouse_down(first.center(), MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_move(second.center(), Some(MouseButton::Left), Modifiers::none());
    visual.simulate_mouse_up(second.center(), MouseButton::Left, Modifiers::none());
    pump_ui(visual);
    settle(visual, harness);
    let reordered: Vec<_> = handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.tabs.tabs().iter().map(|tab| tab.id()).collect()
    });
    assert_eq!(reordered[0], ordered[1]);
}

#[gpui::test]
async fn dropping_two_hundred_files_shows_a_chooser_without_hanging(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let mut paths = Vec::new();
    for index in 0..200 {
        let path = harness.path(&format!("drop-{index}.pgn"));
        harness.fs.put(&path, PGN_ONE);
        paths.push(path);
    }
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let dropped = gpui::ExternalPaths(paths.into_iter().collect());
    workspace_click(&handle, &mut visual, move |ws, cx| ws.on_drop(&dropped, cx));
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_some());
    assert!(visual.debug_bounds("chooser-row-0").is_some());
    let tree = a11y(&mut visual);
    assert!(tree.contains("Alice"));
    assert!(!tree.contains("drop-199.pgn"));
    visual.simulate_keystrokes("escape");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_none());
}

#[gpui::test]
async fn file_deleted_between_listing_and_opening_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("gone.pgn");
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    harness.prompts.push_paths(Ok(Some(vec![path.clone()])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("game-chooser").is_some());
    harness.fs.remove(&path);
    click_debug(&mut visual, "chooser-row-0");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let root = handle.root(cx).expect("root");
    let message = root
        .read_with(cx, |ws, _| ws.problems.front().map(|p| p.message.clone()))
        .unwrap_or_default();
    assert!(message.contains("missing") || message.contains("fehlt"));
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

#[gpui::test]
async fn store_write_failures_are_reported_for_recent_autosave_and_engines(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let store = Arc::new(FailWritesStore::new());
    let path = prepare_single(&harness, "storefail.pgn");
    let launch = Launch {
        paths: vec![path],
        errors: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&store) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("setting") || p.message.contains("Einstellung"))
    }));
    clear_problems(&handle, &mut visual);
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-auto-save");
    settle(&mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    clear_problems(&handle, &mut visual);
    draw(&mut visual);
    add_tab(&mut visual, &harness);
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/x/e")])));
    press_install(&handle, &mut visual, &harness);
    assert!(root.read_with(cx, |ws, _| !ws.problems.is_empty()));
    store.allow();
}

#[gpui::test]
async fn missing_game_during_save_offers_save_as(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "lost.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (_handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, PGN_ONE);
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-save");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "dialog-choice-overwrite");
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    let new_path = harness.path("recovered.pgn");
    harness.prompts.push_new_path(Ok(Some(new_path.clone())));
    click_debug(&mut visual, "dialog-choice-save_as");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(harness.fs.is_file(&new_path));
}

#[gpui::test]
async fn auto_save_conflict_shows_a_dialog_and_write_failure_is_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "autoconflict.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.put(&path, &format!("{PGN_GAME}\n{PGN_ONE}"));
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("decision-dialog").is_some());
    click_debug(&mut visual, "dialog-choice-overwrite");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    let written = harness.fs.text(&path).unwrap();
    assert!(written.contains("Garry") && written.contains("Alice"));
    clear_problems(&handle, &mut visual);
    harness.fs.fail_save_write(true);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.clock.advance(Duration::from_millis(1100));
    workspace_click(&handle, &mut visual, |ws, cx| ws.tick(cx));
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("Could not write"))
    }));
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn manual_save_io_failure_is_reported_and_tab_stays_unsaved(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "iofail.pgn");
    let launch = Launch {
        paths: vec![path.clone()],
        errors: Vec::new(),
    };
    let (handle, mut visual) = open_workspace(
        cx,
        harness.services_with(Arc::clone(&harness.choices) as Arc<dyn ChoiceStore>, launch),
    )
    .await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    edit_glyph_with_keys(&mut visual);
    settle(&mut visual, &harness);
    harness.fs.fail_save_write(true);
    draw(&mut visual);
    click_debug(&mut visual, "toolbar-save");
    pump_ui(&mut visual);
    harness.jobs.run_one();
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|p| p.message.contains("Could not write"))
    }));
    assert!(root.read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .is_some_and(|tab| tab.content().is_unsaved())
    }));
}

#[gpui::test]
async fn recent_files_load_show_and_missing_entries_are_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "recent.pgn");
    harness
        .choices
        .write(
            kingfisher_app::open_game::RECENT_KEY,
            &format!("[\"{}\"]", path.display()),
        )
        .expect("recent");
    harness
        .choices
        .write(kingfisher_app::save_game::AUTO_SAVE_KEY, "false")
        .expect("autosave");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    assert!(visual.debug_bounds("start-recent-0").is_some());
    assert!(!root.read_with(cx, |ws, _| ws.auto_save_setting.enabled));
    click_debug(&mut visual, "start-recent-0");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("edit-game-view").is_some());
    // Remove the file and click a missing recent entry -> notice.
    let harness2 = Harness::new();
    let missing = harness2.path("gone.pgn");
    harness2
        .choices
        .write(
            kingfisher_app::open_game::RECENT_KEY,
            &format!("[\"{}\"]", missing.display()),
        )
        .expect("recent");
    let (_handle2, mut visual2) = open_workspace(cx, harness2.services()).await;
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    click_debug(&mut visual2, "start-recent-0");
    settle(&mut visual2, &harness2);
    draw(&mut visual2);
    assert!(visual2.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn invalid_stored_choices_are_reset_and_reported(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness
        .choices
        .write(kingfisher_app::open_game::RECENT_KEY, "\"broken\"")
        .expect("recent");
    harness
        .choices
        .write(kingfisher_app::save_game::AUTO_SAVE_KEY, "\"broken\"")
        .expect("autosave");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    let root = handle.root(cx).expect("root");
    assert!(root.read_with(cx, |ws, _| ws.problems.len()) >= 2);
    assert!(visual.debug_bounds("workspace-problem").is_some());
}

#[gpui::test]
async fn chooser_cancel_and_invalid_choice_are_ignored(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = harness.path("two.pgn");
    harness.fs.put(&path, &format!("{PGN_ONE}\n{PGN_TWO}"));
    harness.prompts.push_paths(Ok(Some(vec![path])));
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-open-file");
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.on_chooser_event(crate::open_game::ChooserEvent::Choose(99), cx);
    });
    settle(&mut visual, &harness);
    let root = handle.root(cx).expect("root");
    assert_eq!(root.read_with(cx, |ws, _| ws.tabs.len()), 1);
    harness.prompts.push_paths(Ok(None));
    let _ = handle;
}

#[gpui::test]
async fn keyboard_quit_and_empty_shortcuts_are_safe(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    // Number beyond the tab count does nothing.
    visual.simulate_keystrokes("ctrl-9");
    settle(&mut visual, &harness);
    assert_eq!(
        handle
            .root(cx)
            .expect("root")
            .read_with(cx, |ws, _| ws.tabs.len()),
        1
    );
    // Reopen with no closed tabs is safe.
    visual.simulate_keystrokes("ctrl-shift-t");
    settle(&mut visual, &harness);
    // Plain modifiers not handled by the workspace fall through.
    visual.simulate_keystrokes("ctrl-z");
    settle(&mut visual, &harness);
    // Ctrl+Q on a clean window flushes and closes.
    visual.simulate_keystrokes("ctrl-q");
    pump_ui(&mut visual);
    assert!(harness.jobs.pending() > 0);
    harness.jobs.run_one();
    visual.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

fn assert_problem(problem: &crate::report_problem::Problem) {
    assert!(!problem.message.is_empty() && !problem.action.is_empty());
}

#[test]
fn open_errors_translate_for_every_variant() {
    use super::report_problems::open_error_problem;
    use kingfisher_app::open_game::OpenGameError;
    let language = Language::English;
    let errors = [
        OpenGameError::NotFound(PathBuf::from("/a")),
        OpenGameError::IsDirectory(PathBuf::from("/b")),
        OpenGameError::NotAFile(PathBuf::from("/c")),
        OpenGameError::PermissionDenied(PathBuf::from("/d")),
        OpenGameError::TooLarge {
            path: PathBuf::from("/e"),
            size: 99,
        },
        OpenGameError::Utf16(PathBuf::from("/g")),
        OpenGameError::GameOutOfRange { index: 1, count: 2 },
        OpenGameError::NoGame,
        OpenGameError::InvalidFen("bad".to_owned()),
        OpenGameError::UnsupportedUrl("ftp://x".to_owned()),
        OpenGameError::InvalidPath("bad".to_owned()),
        OpenGameError::Io {
            path: PathBuf::from("/h"),
            source: std::io::Error::other("x"),
        },
    ];
    for error in errors {
        assert_problem(&open_error_problem(language, &error));
    }
}

#[test]
fn save_errors_have_understandable_dialog_choices() {
    use kingfisher_app::save_game::SaveGameError;
    let language = Language::English;
    let errors = [
        SaveGameError::ChangedElsewhere(PathBuf::from("/a")),
        SaveGameError::ReadOnly(PathBuf::from("/b")),
        SaveGameError::AlreadyExists(PathBuf::from("/c")),
        SaveGameError::EncodingUnsupported(PathBuf::from("/d")),
        SaveGameError::UnrepresentableCharacter {
            path: PathBuf::from("/e"),
            character: 'x',
        },
        SaveGameError::AmbiguousGame {
            path: PathBuf::from("/f"),
            index: 0,
        },
        SaveGameError::GameMissing {
            path: PathBuf::from("/g"),
            index: 0,
        },
        SaveGameError::Io {
            path: PathBuf::from("/h"),
            source: std::io::Error::other("x"),
        },
    ];
    for error in errors {
        let spec = crate::save_game::save_error_spec(language, &error);
        assert!(!spec.title.is_empty() && !spec.message.is_empty());
        assert!(spec.choices.iter().any(|choice| choice.id == "cancel"));
    }
    let quit = crate::save_game::quit_spec(language, 2, true);
    assert!(quit.choices.iter().any(|choice| choice.id == "save_all"));
    let quit_clean = crate::save_game::quit_spec(language, 1, false);
    assert!(
        quit_clean
            .choices
            .iter()
            .any(|choice| choice.id == "discard_all")
    );
}

#[test]
fn file_issues_restore_and_notices_have_readable_problems() {
    use super::report_problems::*;
    use kingfisher_app::locate_game::TabIssue;
    use kingfisher_app::restore_session::{RestoreNotice, RestoreSessionError, TabReport};
    let language = Language::English;
    let issues = [
        TabIssue::FileChanged {
            path: PathBuf::from("/a"),
        },
        TabIssue::FileMissing {
            path: PathBuf::from("/b"),
        },
        TabIssue::FileUnreadable {
            path: PathBuf::from("/c"),
        },
    ];
    for issue in &issues {
        assert_problem(&issue_problem(language, issue));
        let spec = crate::save_game::close_tab_spec(language, "tab", Some(issue));
        assert!(!spec.message.is_empty());
        let report = TabReport {
            index: 0,
            title: kingfisher_app::arrange_tabs::TabTitle::NewGame,
            issue: issue.clone(),
        };
        assert_problem(&restore_report_problem(language, &report));
    }
    let notices = [
        RestoreNotice::Unreadable {
            backup: PathBuf::from("tabs.json.unreadable-1"),
        },
        RestoreNotice::NewerVersion {
            version: 9,
            backup: PathBuf::from("tabs.json.newer-v9"),
        },
    ];
    for notice in &notices {
        assert_problem(&restore_notice_problem(language, notice));
    }
    let error = RestoreSessionError::Io {
        path: PathBuf::from("tabs.json"),
        source: std::io::Error::other("x"),
    };
    assert_problem(&restore_problem(language, &error));
    assert_problem(&session_write_problem(language, &error));
}

#[test]
fn startup_prompt_analysis_and_storage_problems_are_readable() {
    use super::StartupProblem;
    use super::report_problems::*;
    use kingfisher_app::save_game::SaveGameError;
    let language = Language::English;
    let startup = [
        StartupProblem::ChoiceStoreUnavailable,
        StartupProblem::ChoiceFileMoved(PathBuf::from("b")),
        StartupProblem::ChoiceNewerFormat(2),
        StartupProblem::DataFolderUnavailable(PathBuf::from("/x")),
    ];
    for problem in startup {
        assert_problem(&choice_problem(language, &problem));
    }
    assert_problem(&prompt_problem(
        language,
        &PromptError::new("dialog failed"),
    ));
    let io_save = SaveGameError::Io {
        path: PathBuf::from("/x"),
        source: std::io::Error::other("x"),
    };
    assert!(save_error_problem(language, &io_save).is_some());
    assert!(save_error_problem(language, &SaveGameError::ReadOnly(PathBuf::from("/x"))).is_none());
    assert_problem(&save_io_problem(language, &io_save));
    assert_problem(&analyse_problem(language, &AnalyseError::IllegalMove));
    assert_problem(&store_write_problem(language, &StoreError::ReadOnly));
    assert_problem(&store_reset_problem(language, "name"));
}
