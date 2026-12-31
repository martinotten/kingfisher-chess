//! Play activity wiring through the real window, workspace and PlayGame.

#![allow(
    clippy::cognitive_complexity,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "desktop window tests script an engine and exercise complete play journeys"
)]

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use kingfisher_app::install_engine::InstalledEngines;
use kingfisher_app::open_game::Launch;
use kingfisher_app::play_engine::{
    ClockSetting, PlayError, PlayGame, PlaySettings, PlayTab, StartedGame,
};
use kingfisher_app::run_engine::{
    EngineBinary, EngineDescription, EngineError, EngineLauncher, EngineLog, EngineSession,
    LineSink, OptionValue, SearchEnd, SearchRequest,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_desktop::build_window::build_services;
use kingfisher_desktop::forward_launch::queue_launch;
use kingfisher_desktop::spawn_jobs::BlockingJobs;
use kingfisher_desktop::start_games::LocalPlay;
use kingfisher_desktop::start_runtime::{start_runtime, stop_runtime};
use kingfisher_files::play_engine::FileOpeningBook;
use kingfisher_ui::draw_board::{BoardGeometry, Orientation as BoardOrientation};
use kingfisher_ui::open_window::{PlayRequest, PlayRuntime, SpawnJobs, Workspace, open_window};
use kingfisher_ui::translate_text::Language;
use shakmaty::Square;
use tempfile::tempdir;
use tokio::runtime::Runtime;
use tokio::sync::oneshot;

const PATIENCE: Duration = Duration::from_secs(20);

struct ScriptedSession {
    description: EngineDescription,
    closed: Arc<AtomicUsize>,
}

impl EngineSession for ScriptedSession {
    fn description(&self) -> &EngineDescription {
        &self.description
    }

    fn configure<'a>(
        &'a mut self,
        _options: &'a [OptionValue],
    ) -> BoxFuture<'a, Result<(), EngineError>> {
        Box::pin(async { Ok(()) })
    }

    fn search<'a>(
        &'a mut self,
        _request: SearchRequest,
        cancel: Cancel,
        _on_line: LineSink,
    ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
        Box::pin(async move {
            cancel.cancelled().await;
            Err(EngineError::Cancelled)
        })
    }

    fn log(&self) -> EngineLog {
        EngineLog::new(32)
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        self.closed.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {})
    }
}

struct ScriptedLauncher {
    gates: Mutex<VecDeque<oneshot::Receiver<()>>>,
    launches: AtomicUsize,
    closed: Arc<AtomicUsize>,
}

impl ScriptedLauncher {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            gates: Mutex::new(VecDeque::new()),
            launches: AtomicUsize::new(0),
            closed: Arc::new(AtomicUsize::new(0)),
        })
    }

    fn gate(&self) -> oneshot::Sender<()> {
        let (sender, receiver) = oneshot::channel();
        self.gates.lock().expect("gates").push_back(receiver);
        sender
    }

    fn launches(&self) -> usize {
        self.launches.load(Ordering::SeqCst)
    }
}

impl EngineLauncher for ScriptedLauncher {
    fn launch(
        &self,
        _engine: EngineBinary,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
        let gate = self.gates.lock().expect("gates").pop_front();
        self.launches.fetch_add(1, Ordering::SeqCst);
        let closed = Arc::clone(&self.closed);
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.await.unwrap_or(());
            }
            Ok(Box::new(ScriptedSession {
                description: EngineDescription {
                    name: "Scripted Engine".to_owned(),
                    author: String::new(),
                    options: Vec::new(),
                },
                closed,
            }) as Box<dyn EngineSession>)
        })
    }
}

struct StartHold {
    ready: Arc<AtomicBool>,
    release: oneshot::Receiver<()>,
}

struct TestPlay {
    inner: Arc<LocalPlay>,
    starts: Arc<AtomicUsize>,
    closes: Arc<AtomicUsize>,
    hold: Mutex<Option<StartHold>>,
}

impl TestPlay {
    fn new(inner: LocalPlay) -> Arc<Self> {
        Arc::new(Self {
            inner: Arc::new(inner),
            starts: Arc::new(AtomicUsize::new(0)),
            closes: Arc::new(AtomicUsize::new(0)),
            hold: Mutex::new(None),
        })
    }

    fn hold_next_start(&self) -> (Arc<AtomicBool>, oneshot::Sender<()>) {
        let ready = Arc::new(AtomicBool::new(false));
        let (release, receiver) = oneshot::channel();
        *self.hold.lock().expect("hold") = Some(StartHold {
            ready: Arc::clone(&ready),
            release: receiver,
        });
        (ready, release)
    }

    fn starts(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }

    fn closes(&self) -> usize {
        self.closes.load(Ordering::SeqCst)
    }
}

impl PlayRuntime for TestPlay {
    fn start(&self, request: PlayRequest) -> BoxFuture<'static, Result<StartedGame, PlayError>> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        let hold = self.hold.lock().expect("hold").take();
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            let result = inner.start(request).await;
            if let Some(hold) = hold
                && result.is_ok()
            {
                hold.ready.store(true, Ordering::SeqCst);
                hold.release.await.unwrap_or(());
            }
            result
        })
    }

    fn close(&self, tab: PlayTab) -> BoxFuture<'static, ()> {
        self.closes.fetch_add(1, Ordering::SeqCst);
        self.inner.close(tab)
    }

    fn close_game(&self, game: PlayGame) -> BoxFuture<'static, ()> {
        self.closes.fetch_add(1, Ordering::SeqCst);
        self.inner.close_game(game)
    }
}

struct TrackedJobs {
    inner: BlockingJobs,
    active: Arc<AtomicUsize>,
}

impl SpawnJobs for TrackedJobs {
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        let active = Arc::clone(&self.active);
        active.fetch_add(1, Ordering::SeqCst);
        self.inner.spawn_blocking(Box::new(move || {
            work();
            active.fetch_sub(1, Ordering::SeqCst);
        }));
    }
}

struct TestApp {
    _window: WindowHandle<Workspace>,
    visual: VisualTestContext,
    runtime: Runtime,
    play: Arc<TestPlay>,
    launcher: Arc<ScriptedLauncher>,
    jobs_active: Arc<AtomicUsize>,
}

impl TestApp {
    async fn open(
        cx: &mut TestAppContext,
        profile: &Path,
        launcher: Arc<ScriptedLauncher>,
        clock: Arc<Mutex<Duration>>,
    ) -> Self {
        cx.executor().allow_parking();
        cx.update(|cx| Language::English.apply(cx));
        let runtime = start_runtime().expect("runtime");
        let mut services = build_services(
            profile.to_path_buf(),
            queue_launch(Launch::default()).1,
            runtime.handle().clone(),
        );
        let local = LocalPlay::new(
            runtime.handle().clone(),
            launcher.clone(),
            Arc::new(FileOpeningBook),
        );
        let play = TestPlay::new(local);
        services.play.runtime = play.clone();
        let clock_for_workspace = Arc::clone(&clock);
        services.workspace.clock = Arc::new(move || *clock_for_workspace.lock().expect("clock"));
        let jobs_active = Arc::new(AtomicUsize::new(0));
        services.workspace.jobs = Arc::new(TrackedJobs {
            inner: BlockingJobs::new(runtime.handle().clone()),
            active: Arc::clone(&jobs_active),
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
        let mut app = Self {
            _window: window,
            visual,
            runtime,
            play,
            launcher,
            jobs_active,
        };
        app.wait_until("the restored profile", |app| {
            app.jobs_active.load(Ordering::SeqCst) == 0
        });
        app.pump();
        app.pump();
        app
    }

    fn pump(&mut self) {
        std::thread::sleep(Duration::from_millis(10));
        self.visual.run_until_parked();
        self.visual.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.refresh();
        });
        self.visual.run_until_parked();
    }

    fn wait_until(&mut self, what: &str, mut check: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        loop {
            self.pump();
            if check(self) {
                return;
            }
            assert!(start.elapsed() < PATIENCE, "waited in vain for: {what}");
        }
    }

    fn wait_for(&mut self, id: &str) {
        let id = name(id);
        self.wait_until(id, |app| app.visual.debug_bounds(id).is_some());
    }

    fn click(&mut self, id: &str) {
        let id = name(id);
        self.wait_for(id);
        let bounds = self.visual.debug_bounds(id).expect("just seen");
        self.visual
            .simulate_click(bounds.center(), Modifiers::none());
        self.pump();
    }

    fn a11y(&mut self) -> String {
        self.visual.update(|window, _| window.refresh());
        self.visual
            .update(|window, _| window.debug_a11y_tree_json())
            .unwrap_or_default()
    }

    fn click_square(&mut self, square: &str) {
        self.wait_for("enter-move-hit");
        let board = self
            .visual
            .debug_bounds(name("enter-move-hit"))
            .expect("just seen");
        let geometry =
            BoardGeometry::new(f32::from(board.size.width), BoardOrientation::WhiteBottom);
        let square: Square = square.parse().expect("square");
        let (x, y) = geometry.square_center(square).expect("square centre");
        let point = gpui::point(board.origin.x + gpui::px(x), board.origin.y + gpui::px(y));
        self.visual.simulate_click(point, Modifiers::none());
        self.pump();
    }

    fn open_play_tab(&mut self) {
        self.click("start-play-engine");
        self.wait_for("play-setup");
    }

    fn press(&mut self, keys: &str) {
        self.visual.simulate_keystrokes(keys);
        self.pump();
    }

    fn start_game(&mut self) {
        self.click("play-start-game");
        self.wait_for("play-game");
    }

    fn finish(self) {
        let Self {
            mut visual,
            runtime,
            ..
        } = self;
        visual.update(|window, _| window.remove_window());
        visual.run_until_parked();
        stop_runtime(runtime);
    }
}

fn name(element: &str) -> &'static str {
    Box::leak(element.to_owned().into_boxed_str())
}

fn seed_engine(profile: &Path, name: &str) {
    let (store, _) = kingfisher_files::remember_choice::open(profile).expect("choices open");
    let mut engines = InstalledEngines::default();
    engines
        .add(EngineBinary::new("/scripts/scripted-engine"), name)
        .expect("engine added");
    engines.save(&store).expect("engines stored");
}

fn seed_timed_settings(profile: &Path) {
    let (store, _) = kingfisher_files::remember_choice::open(profile).expect("choices open");
    let mut settings = PlaySettings::default();
    settings.first.clock = ClockSetting::Timed {
        initial_millis: 1_000,
        increment_millis: 0,
    };
    settings.second.clock = settings.first.clock;
    settings.save(&store).expect("settings stored");
}

fn installed_names(profile: &Path) -> Vec<String> {
    let (store, _) = kingfisher_files::remember_choice::open(profile).expect("choices open");
    InstalledEngines::load(&store)
        .0
        .entries()
        .iter()
        .map(|engine| engine.name().to_owned())
        .collect()
}

fn zero_clock() -> Arc<Mutex<Duration>> {
    Arc::new(Mutex::new(Duration::ZERO))
}

#[gpui::test]
async fn closing_a_started_game_without_moves_does_not_ask(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let launcher = ScriptedLauncher::new();
    let mut app = TestApp::open(cx, profile.path(), launcher, zero_clock()).await;
    app.open_play_tab();
    app.start_game();
    app.click("tab-close-2");
    app.wait_until("the tab closes without a question", |app| {
        app.visual.debug_bounds(name("tab-2")).is_none()
            && app.visual.debug_bounds(name("decision-dialog")).is_none()
    });
    assert_eq!(app.play.closes(), 1);
    app.finish();
}

#[gpui::test]
async fn closing_a_running_game_asks_then_hands_it_to_the_save_question(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let launcher = ScriptedLauncher::new();
    let mut app = TestApp::open(cx, profile.path(), launcher, zero_clock()).await;
    app.open_play_tab();
    app.start_game();
    app.click_square("e2");
    app.click_square("e4");
    app.wait_for("play-move-0");
    app.press("ctrl-w");
    app.wait_for("dialog-choice-cancel");
    assert!(app.a11y().contains("Game is still running"));
    app.click("dialog-choice-cancel");
    app.wait_until("the dialog closes", |app| {
        app.visual.debug_bounds(name("decision-dialog")).is_none()
    });
    assert_eq!(app.play.closes(), 0);
    assert!(app.visual.debug_bounds(name("play-game")).is_some());
    app.press("ctrl-w");
    app.wait_for("dialog-choice-end_game");
    app.click("dialog-choice-end_game");
    app.wait_for("dialog-choice-cancel");
    assert_eq!(app.play.closes(), 1);
    assert!(app.a11y().contains("Close tab"));
    app.click("dialog-choice-cancel");
    app.wait_for("edit-game-view");
    app.wait_until("the save question closes", |app| {
        app.visual.debug_bounds(name("decision-dialog")).is_none()
    });
    assert!(app.visual.debug_bounds(name("play-setup")).is_none());
    assert!(app.visual.debug_bounds(name("play-game")).is_none());
    assert!(app.visual.debug_bounds(name("tab-2")).is_some());
    let tree = app.a11y();
    assert!(tree.contains("e4"), "{tree}");
    app.finish();
}

#[gpui::test]
async fn finished_game_analyse_selects_adjacent_tab_and_returns_to_setup(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let launcher = ScriptedLauncher::new();
    let mut app = TestApp::open(cx, profile.path(), launcher, zero_clock()).await;
    app.open_play_tab();
    app.start_game();
    app.click_square("e2");
    app.click_square("e4");
    app.wait_for("play-move-0");
    app.click("play-resign");
    app.wait_for("play-resign-confirm");
    app.click("play-resign-confirm");
    app.wait_for("play-result");
    app.click("play-analyse");
    app.wait_for("edit-game-view");
    assert!(app.visual.debug_bounds(name("tab-2")).is_some());
    assert!(app.visual.debug_bounds(name("tab-3")).is_some());
    let tree = app.a11y();
    assert!(tree.contains("e4"), "{tree}");
    assert_eq!(app.play.closes(), 1);
    app.click("tab-2");
    app.wait_for("play-setup");
    app.finish();
}

#[gpui::test]
async fn play_again_starts_a_rematch_beside_the_old_game(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let launcher = ScriptedLauncher::new();
    let mut app = TestApp::open(cx, profile.path(), launcher, zero_clock()).await;
    app.open_play_tab();
    app.start_game();
    app.click_square("e2");
    app.click_square("e4");
    app.wait_for("play-move-0");
    app.click("play-resign");
    app.wait_for("play-resign-confirm");
    app.click("play-resign-confirm");
    app.wait_for("play-result");
    app.click("play-play-again");
    app.wait_until("the rematch is running", |app| {
        app.visual.debug_bounds(name("play-result")).is_none()
            && app.visual.debug_bounds(name("play-game")).is_some()
    });
    assert!(app.visual.debug_bounds(name("tab-2")).is_some());
    assert!(app.visual.debug_bounds(name("tab-3")).is_some());
    assert_eq!(app.play.closes(), 1);
    app.click("tab-3");
    app.wait_for("edit-game-view");
    let tree = app.a11y();
    assert!(tree.contains("e4"), "{tree}");
    app.click("tab-2");
    app.wait_for("play-game");
    app.finish();
}

#[gpui::test]
async fn two_play_tabs_keep_independent_start_jobs_across_tab_switches(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    seed_engine(profile.path(), "Scripted Engine");
    let launcher = ScriptedLauncher::new();
    let first_gate = launcher.gate();
    let second_gate = launcher.gate();
    let mut app = TestApp::open(cx, profile.path(), launcher, zero_clock()).await;
    app.open_play_tab();
    app.click("play-start-game");
    app.wait_for("play-starting");
    app.click("tab-new");
    app.wait_for("start-page");
    app.open_play_tab();
    app.click("play-start-game");
    app.wait_for("play-starting");
    app.wait_until("both starts reached the launcher", |app| {
        app.launcher.launches() == 2 && app.play.starts() == 2
    });
    second_gate.send(()).unwrap_or(());
    app.wait_for("play-game");
    app.click("tab-2");
    app.wait_for("play-starting");
    first_gate.send(()).unwrap_or(());
    app.wait_for("play-game");
    assert_eq!(app.play.closes(), 0);
    app.finish();
}

#[gpui::test]
async fn a_closed_play_tab_discards_and_closes_a_late_start_result(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    let launcher = ScriptedLauncher::new();
    let mut app = TestApp::open(cx, profile.path(), launcher, zero_clock()).await;
    let (ready, release) = app.play.hold_next_start();
    app.open_play_tab();
    app.click("play-start-game");
    app.wait_for("play-starting");
    app.wait_until("the started game waits for delivery", |_| {
        ready.load(Ordering::SeqCst)
    });
    app.click("tab-close-2");
    app.wait_until("the tab closes", |app| {
        app.visual.debug_bounds(name("tab-2")).is_none()
    });
    assert_eq!(app.play.closes(), 1);
    release.send(()).unwrap_or(());
    app.wait_until("the late game closes", |app| app.play.closes() == 2);
    app.wait_until("the workspace stays empty", |app| {
        app.a11y().contains("No tab open")
    });
    app.finish();
}

#[gpui::test]
async fn engine_rename_and_removal_during_a_running_game_never_hide_the_game(
    cx: &mut TestAppContext,
) {
    let profile = tempdir().expect("profile");
    seed_engine(profile.path(), "Used Engine");
    let launcher = ScriptedLauncher::new();
    let mut app = TestApp::open(cx, profile.path(), launcher, zero_clock()).await;
    app.open_play_tab();
    app.start_game();
    app.wait_until("the engine launches", |app| app.launcher.launches() == 1);
    app.click("sidebar-engines");
    app.wait_for("engines-page");
    app.click("engine-name-field");
    app.visual.simulate_keystrokes("ctrl-a");
    app.visual.simulate_input("Renamed");
    app.visual.simulate_keystrokes("enter");
    app.pump();
    app.wait_until("the engine rename is stored", |_| {
        installed_names(profile.path()) == ["Renamed"]
    });
    app.click("sidebar-play");
    app.wait_for("play-game");
    assert!(
        app.visual
            .debug_bounds(name("play-engine-failure"))
            .is_none()
    );
    assert!(app.visual.debug_bounds(name("decision-dialog")).is_none());
    app.click("sidebar-engines");
    app.wait_for("engines-page");
    app.click("engine-remove");
    app.click("engine-remove-confirm");
    app.wait_until("the engine is removed", |_| {
        installed_names(profile.path()).is_empty()
    });
    app.click("sidebar-play");
    app.wait_for("play-game");
    assert!(
        app.visual
            .debug_bounds(name("play-engine-failure"))
            .is_none()
    );
    assert_eq!(app.play.closes(), 0);
    app.finish();
}

#[gpui::test]
async fn a_background_timed_game_still_loses_on_time(cx: &mut TestAppContext) {
    let profile = tempdir().expect("profile");
    seed_timed_settings(profile.path());
    let launcher = ScriptedLauncher::new();
    let clock = zero_clock();
    let mut app = TestApp::open(cx, profile.path(), launcher, Arc::clone(&clock)).await;
    app.open_play_tab();
    app.start_game();
    app.click("tab-new");
    app.wait_for("start-page");
    *clock.lock().expect("clock") += Duration::from_millis(1_100);
    app.visual
        .executor()
        .advance_clock(Duration::from_millis(1_100));
    app.visual.run_until_parked();
    app.pump();
    app.click("tab-2");
    app.wait_for("play-result");
    let tree = app.a11y();
    assert!(tree.contains("Black wins"), "{tree}");
    assert!(tree.contains("time"), "{tree}");
    app.finish();
}
