#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests create paused Tokio runtimes to drive the async analysis driver"
)]

mod browse_positions;
mod build_arrows;
mod judge_searches;
mod report_failures;
mod run_driver;
mod store_results;

use super::judge_searches::{Decision, NAVIGATION_DELAY, UPDATE_INTERVAL};
use super::publish_analysis::AnalysisSnapshot;
use super::publish_analysis::{
    EngineConfig, EngineStatus, PositionPath, SearchSettings, ShownLines,
};
use super::send_commands::{Command, Effect, EngineSearch, Event, LineReport, SearchToken};
use super::store_results::{CACHE_CAPACITY, CacheEntry, CacheKey, ResultCache};
use super::{
    AnalyseError, Analysis, BarEvaluation, EvalArrow, EvalLine, arrows_for_lines,
    build_eval_arrows, evaluate_bar,
};
use crate::run_engine::EngineId;
use crate::run_engine::{
    BestMove, EngineBinary, EngineDescription, EngineError, EngineLauncher, EngineLog,
    EngineLogDirection, EngineOption, EngineSession, LineSink, MultiPv, OptionRejection,
    OptionValue, ScoreBound, SearchEnd, SearchLimit, SearchLine, SearchRequest, write_engine_log,
};
use crate::run_jobs::Cancel;
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use kingfisher_domain::position_score::{Score, Wdl};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move, Position, Role, Square};
use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

const OTHER_FEN: &str = "8/8/8/8/8/8/4K2k/R7 w - - 0 1";

const THIRD_FEN: &str = "8/8/8/8/8/8/4K2k/1R6 w - - 0 1";

const MATE_FEN: &str = "7k/6Q1/6K1/8/8/8/8/8 b - - 0 1";

const STALEMATE_FEN: &str = "7k/5Q2/6K1/8/8/8/8/8 b - - 0 1";

fn position(fen: &str) -> Chess {
    fen.parse::<Fen>()
        .unwrap()
        .into_position::<Chess>(CastlingMode::Standard)
        .unwrap()
}

fn start_position() -> Chess {
    position(START_FEN)
}

fn other_position() -> Chess {
    position(OTHER_FEN)
}

fn third_position() -> Chess {
    position(THIRD_FEN)
}

fn mate_position() -> Chess {
    position(MATE_FEN)
}

fn stalemate_position() -> Chess {
    position(STALEMATE_FEN)
}

fn id(value: &str) -> EngineId {
    EngineId::new(value)
}

fn config(name: &str) -> EngineConfig {
    EngineConfig::new(
        id(name),
        EngineBinary::new(engine_path(name)),
        SearchSettings::default(),
    )
}

fn config_with_settings(name: &str, settings: SearchSettings) -> EngineConfig {
    EngineConfig::new(id(name), EngineBinary::new(engine_path(name)), settings)
}

fn path_at(position: Chess) -> PositionPath {
    PositionPath::new(position, Vec::new()).unwrap()
}

fn path_with(start: &Chess, moves: &[&str]) -> PositionPath {
    let mut current = start.clone();
    let mut played = Vec::new();
    for token in moves {
        let mv = uci_move(&current, token);
        current = current.play(mv).unwrap();
        played.push(mv);
    }
    PositionPath::new(start.clone(), played).unwrap()
}

fn assert_no_live(state: &FakeState) {
    let inner = state.lock();
    assert_eq!(inner.live, 0);
    assert_eq!(inner.created, inner.dropped.len());
    assert!(inner.active.is_empty());
}

async fn wait_no_actors(shared: &Arc<super::store_actors::Shared>) {
    for _ in 0..1000 {
        if shared.actor_count() == 0 {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("actor tasks remain");
}

fn spin(name: &str, value: i64) -> OptionValue {
    OptionValue::Spin {
        name: name.into(),
        value,
    }
}

fn check(name: &str, value: bool) -> OptionValue {
    OptionValue::Check {
        name: name.into(),
        value,
    }
}

fn combo(name: &str, value: &str) -> OptionValue {
    OptionValue::Combo {
        name: name.into(),
        value: value.into(),
    }
}

fn text(name: &str, value: &str) -> OptionValue {
    OptionValue::String {
        name: name.into(),
        value: value.into(),
    }
}

fn uci_move(position: &Chess, token: &str) -> Move {
    UciMove::from_ascii(token.as_bytes())
        .unwrap()
        .to_move(position)
        .unwrap()
}

fn search_line(rank: u16, depth: u32, cp: i32, pv: Vec<Move>) -> SearchLine {
    SearchLine {
        multipv: MultiPv::new(rank).unwrap(),
        depth,
        seldepth: depth,
        nodes: 1_000,
        nps: 2_000,
        hashfull: 0,
        tbhits: 0,
        time: Duration::from_millis(10),
        score: Score::Centipawns(cp),
        bound: ScoreBound::Exact,
        wdl: Some(Wdl {
            win: 500,
            draw: 300,
            loss: 200,
        }),
        pv,
    }
}

fn line_in(position: &Chess, spec: (u16, u32, i32), moves: &[&str]) -> SearchLine {
    let (rank, depth, cp) = spec;
    let pv = moves
        .iter()
        .map(|token| uci_move(position, token))
        .collect();
    search_line(rank, depth, cp, pv)
}

fn start_line(rank: u16, depth: u32, cp: i32) -> SearchLine {
    line_in(&start_position(), (rank, depth, cp), &["e2e4"])
}

fn snapshot_engine<'a>(snapshot: &'a AnalysisSnapshot, name: &str) -> &'a super::EngineAnalysis {
    snapshot.engine(&id(name)).unwrap()
}

fn status(decision: &Decision, name: &str) -> EngineStatus {
    snapshot_engine(&decision.snapshot(), name).status.clone()
}

// --- scripted fake engine -------------------------------------------------

#[derive(Clone, Copy)]
enum FakeFault {
    NotFound,
    NotExecutable,
    NotAnEngine,
    Silent,
    Crashed,
}

impl FakeFault {
    fn error(self, path: &Path) -> EngineError {
        match self {
            Self::NotFound => EngineError::NotFound(path.to_path_buf()),
            Self::NotExecutable => EngineError::NotExecutable(path.to_path_buf()),
            Self::NotAnEngine => EngineError::NotAnEngine,
            Self::Silent => EngineError::Silent,
            Self::Crashed => EngineError::Crashed {
                stderr: vec!["err".into()],
                stdout: vec!["out".into()],
            },
        }
    }
}

#[derive(Clone, Default)]
struct FakeScript {
    launch_fault: Option<FakeFault>,
    launch_waits_cancel: bool,
    launch_delay: Duration,
    configure_delay: Duration,
    description_options: Vec<EngineOption>,
    reject_option: Option<(String, OptionRejection)>,
    configure_hangs: bool,
    silent_on_cancel: bool,
    close_hangs: bool,
    panic_launch: bool,
}

enum FakeDirective {
    Finish,
    Fail(EngineError),
}

struct ActiveFake {
    id: u64,
    request: SearchRequest,
    sink: LineSink,
    control: UnboundedSender<FakeDirective>,
}

#[derive(Default)]
struct FakeInner {
    scripts: BTreeMap<PathBuf, FakeScript>,
    launches: Vec<PathBuf>,
    launch_cancels: Vec<Cancel>,
    configures: Vec<(PathBuf, Vec<OptionValue>)>,
    searches: Vec<(PathBuf, SearchRequest)>,
    cancelled: Vec<(PathBuf, Chess)>,
    closes_started: Vec<PathBuf>,
    created: usize,
    live: usize,
    dropped: Vec<PathBuf>,
    active: BTreeMap<PathBuf, ActiveFake>,
    next_search: u64,
}

#[derive(Default)]
struct FakeState {
    inner: Mutex<FakeInner>,
}

impl FakeState {
    fn lock(&self) -> MutexGuard<'_, FakeInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn set_script(&self, name: &str, script: FakeScript) {
        self.lock()
            .scripts
            .insert(PathBuf::from(engine_path(name)), script);
    }

    fn script_for(&self, path: &Path) -> FakeScript {
        self.lock().scripts.get(path).cloned().unwrap_or_default()
    }

    fn emit(&self, name: &str, lines: Vec<SearchLine>) {
        let mut inner = self.lock();
        let active = inner.active.get_mut(Path::new(&engine_path(name))).unwrap();
        for line in lines {
            active.sink.call(line);
        }
    }

    fn finish(&self, name: &str) {
        let inner = self.lock();
        let active = inner.active.get(Path::new(&engine_path(name))).unwrap();
        drop(active.control.send(FakeDirective::Finish));
    }

    fn fail(&self, name: &str, error: EngineError) {
        let inner = self.lock();
        let active = inner.active.get(Path::new(&engine_path(name))).unwrap();
        drop(active.control.send(FakeDirective::Fail(error)));
    }

    fn active_names(&self) -> Vec<String> {
        self.lock()
            .active
            .keys()
            .map(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }

    fn active_request(&self, name: &str) -> Option<SearchRequest> {
        self.lock()
            .active
            .get(Path::new(&engine_path(name)))
            .map(|active| active.request.clone())
    }

    fn remove_active(&self, path: &Path, id: u64) {
        let mut inner = self.lock();
        if inner.active.get(path).is_some_and(|active| active.id == id) {
            inner.active.remove(path);
        }
    }
}

fn engine_path(name: &str) -> String {
    format!("/engines/{name}")
}

fn has_engine_name(path: &Path, name: &str) -> bool {
    path.file_name().and_then(|value| value.to_str()) == Some(name)
}

struct FakeLauncher {
    state: Arc<FakeState>,
}

impl EngineLauncher for FakeLauncher {
    fn launch(
        &self,
        engine: EngineBinary,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let script = state.script_for(&engine.path);
            {
                let mut inner = state.lock();
                inner.launches.push(engine.path.clone());
                inner.launch_cancels.push(cancel.clone());
            }
            if script.panic_launch {
                panic!("scripted launcher panic");
            }
            if !script.launch_delay.is_zero() {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err(EngineError::Cancelled),
                    _ = tokio::time::sleep(script.launch_delay) => {}
                }
            }
            if script.launch_waits_cancel {
                cancel.cancelled().await;
                return Err(EngineError::Cancelled);
            }
            if cancel.is_cancelled() {
                return Err(EngineError::Cancelled);
            }
            if let Some(fault) = script.launch_fault {
                return Err(fault.error(&engine.path));
            }
            Ok(Box::new(FakeSession::new(
                state,
                engine.path,
                script.description_options,
            )) as Box<dyn EngineSession>)
        })
    }
}

struct FakeSession {
    path: PathBuf,
    state: Arc<FakeState>,
    description: EngineDescription,
    log: EngineLog,
}

impl FakeSession {
    fn new(state: Arc<FakeState>, path: PathBuf, options: Vec<EngineOption>) -> Self {
        {
            let mut inner = state.lock();
            inner.created += 1;
            inner.live += 1;
        }
        let name = path.to_string_lossy().into_owned();
        let log = EngineLog::new(4);
        log.record(EngineLogDirection::Received, format!("id name {name}"));
        Self {
            path,
            state,
            description: EngineDescription {
                name,
                author: "test".into(),
                options,
            },
            log,
        }
    }
}

impl EngineSession for FakeSession {
    fn description(&self) -> &EngineDescription {
        &self.description
    }

    fn configure<'a>(
        &'a mut self,
        options: &'a [OptionValue],
    ) -> BoxFuture<'a, Result<(), EngineError>> {
        let state = Arc::clone(&self.state);
        let path = self.path.clone();
        let options = options.to_vec();
        Box::pin(async move {
            let script = state.script_for(&path);
            state.lock().configures.push((path, options.clone()));
            if !script.configure_delay.is_zero() {
                tokio::time::sleep(script.configure_delay).await;
            }
            if script.configure_hangs {
                std::future::pending::<()>().await;
            }
            if let Some((name, reason)) = script.reject_option
                && options.iter().any(|option| option.name() == name)
            {
                return Err(EngineError::RejectedOption { name, reason });
            }
            Ok(())
        })
    }

    fn search<'a>(
        &'a mut self,
        request: SearchRequest,
        cancel: Cancel,
        on_line: LineSink,
    ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
        let state = Arc::clone(&self.state);
        let path = self.path.clone();
        Box::pin(async move {
            let script = state.script_for(&path);
            let (control, mut receiver) = unbounded_channel();
            let (id, position) = {
                let mut inner = state.lock();
                inner.next_search += 1;
                let id = inner.next_search;
                inner.searches.push((path.clone(), request.clone()));
                let position = request.position.clone();
                inner.active.insert(
                    path.clone(),
                    ActiveFake {
                        id,
                        request,
                        sink: on_line,
                        control,
                    },
                );
                (id, position)
            };
            let result = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    state.lock().cancelled.push((path.clone(), position));
                    if script.silent_on_cancel {
                        Err(EngineError::Silent)
                    } else {
                        Ok(SearchEnd {
                        best_move: BestMove::None,
                        ponder: None,
                    })
                    }
                }
                directive = receiver.recv() => match directive {
                    Some(FakeDirective::Finish) => Ok(SearchEnd {
                        best_move: BestMove::None,
                        ponder: None,
                    }),
                    Some(FakeDirective::Fail(error)) => Err(error),
                    None => Err(EngineError::Cancelled),
                },
            };
            state.remove_active(&path, id);
            result
        })
    }

    fn log(&self) -> EngineLog {
        self.log.clone()
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        let path = self.path.clone();
        let state = Arc::clone(&self.state);
        let session = self;
        Box::pin(async move {
            let _keep_alive = session;
            let script = state.script_for(&path);
            state.lock().closes_started.push(path);
            if script.close_hangs {
                std::future::pending::<()>().await;
            }
        })
    }
}

impl Drop for FakeSession {
    fn drop(&mut self) {
        let mut inner = self.state.lock();
        inner.live = inner.live.saturating_sub(1);
        inner.dropped.push(self.path.clone());
    }
}

fn launcher(state: &Arc<FakeState>) -> Arc<dyn EngineLauncher> {
    Arc::new(FakeLauncher {
        state: Arc::clone(state),
    })
}

fn analysis_with(state: &Arc<FakeState>, configs: Vec<EngineConfig>, position: Chess) -> Analysis {
    analysis_with_path(state, configs, path_at(position))
}

fn analysis_with_path(
    state: &Arc<FakeState>,
    configs: Vec<EngineConfig>,
    position: PositionPath,
) -> Analysis {
    Analysis::new(launcher(state), &Handle::current(), position, configs).unwrap()
}

async fn settle() {
    for _ in 0..40 {
        tokio::task::yield_now().await;
    }
}

async fn advance(ms: u64) {
    tokio::time::advance(Duration::from_millis(ms)).await;
    settle().await;
}

async fn expect_changed(analysis: &Analysis) {
    for _ in 0..400 {
        if analysis.changed().now_or_never().is_some() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("expected a change notification");
}

async fn wait_for(state: &FakeState, check: impl Fn(&FakeState) -> bool) {
    for _ in 0..1000 {
        if check(state) {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("condition was not reached");
}

async fn start_engine(analysis: &Analysis, state: &FakeState, name: &str) {
    analysis.set_engine_enabled(&id(name), true).unwrap();
    expect_changed(analysis).await;
    advance(100).await;
    wait_for(state, |state| {
        state.active_names().iter().any(|active| active == name)
    })
    .await;
}

async fn wait_snapshot(analysis: &Analysis, check: impl Fn(&AnalysisSnapshot) -> bool) {
    for _ in 0..1000 {
        if check(&analysis.snapshot()) {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!(
        "snapshot condition was not reached: {:?}",
        analysis.snapshot()
    );
}

async fn wait_engine_status(analysis: &Analysis, name: &str, status: EngineStatus) {
    wait_snapshot(analysis, |snapshot| {
        snapshot
            .engine(&id(name))
            .is_some_and(|engine| engine.status == status)
    })
    .await;
}

async fn wait_engine_depth(analysis: &Analysis, name: &str, depth: u32) {
    wait_snapshot(analysis, |snapshot| {
        snapshot.engine(&id(name)).is_some_and(|engine| {
            engine
                .lines
                .lines()
                .first()
                .is_some_and(|line| line.depth == depth)
        })
    })
    .await;
}

async fn enable_engines(analysis: &Analysis, state: &FakeState, names: &[&str]) {
    for name in names {
        analysis.set_engine_enabled(&id(name), true).unwrap();
    }
    for name in names {
        wait_snapshot(analysis, |snapshot| {
            snapshot
                .engine(&id(name))
                .is_some_and(|engine| engine.enabled)
        })
        .await;
    }
    advance(100).await;
    wait_for(state, |state| {
        let active = state.active_names();
        names
            .iter()
            .all(|name| active.iter().any(|current| current == name))
    })
    .await;
}

async fn wait_dropped(state: &FakeState, name: &str) {
    wait_for(state, |state| {
        state
            .lock()
            .dropped
            .iter()
            .any(|path| has_engine_name(path, name))
    })
    .await;
}

async fn wait_request(state: &FakeState, name: &str, check: impl Fn(&SearchRequest) -> bool) {
    wait_for(state, |state| {
        state
            .active_request(name)
            .is_some_and(|request| check(&request))
    })
    .await;
}

async fn close_and_assert_clean(analysis: Analysis, state: &FakeState) {
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(state);
}
