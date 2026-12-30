#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests drive review jobs on a Tokio runtime"
)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::future::BoxFuture;
use kingfisher_domain::edit_tree::{Edit, Editor, Revision};
use kingfisher_domain::game_tree::Glyph;
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::position_score::{Score, Wdl};
use kingfisher_domain::rate_moves::MoveQuality;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move, Position};
use tokio::runtime::Handle;

use crate::remember_choice::{ChoiceStore, MemoryStore};
use crate::review_game::{
    GameReview, ReviewEngine, ReviewError, ReviewFailure, ReviewLimit, ReviewOptions, ReviewProgress,
    ReviewRequest, ReviewSettingName, ReviewSettings, ReviewStatus,
};
use crate::run_engine::{
    BestMove, EngineBinary, EngineDescription, EngineError, EngineLauncher, EngineLog, EngineSession,
    LineSink, MultiPv, OptionValue, SearchEnd, SearchLine, SearchLimit, SearchRequest,
};

#[derive(Clone, Debug)]
struct FakeLine {
    score: Score,
    wdl: Option<Wdl>,
    pv: Vec<&'static str>,
}

#[derive(Clone, Debug)]
enum Behavior {
    Reply(Vec<FakeLine>),
    Fail(EngineError),
    Hang,
    Lie,
}

#[derive(Clone, Debug)]
enum LaunchMode {
    Ready,
    Fail(EngineError),
    WaitCancel,
}

#[derive(Default)]
struct FakeState {
    live: usize,
    created: usize,
    closed: usize,
    configured: Vec<Vec<OptionValue>>,
    requests: Vec<SearchRequest>,
    behaviors: VecDeque<Behavior>,
    launch_modes: VecDeque<LaunchMode>,
    neutral: bool,
}

struct FakeEngine {
    state: Arc<Mutex<FakeState>>,
}

impl FakeEngine {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeState {
                neutral: true,
                ..FakeState::default()
            })),
        }
    }

    fn launcher(&self) -> Arc<dyn EngineLauncher> {
        Arc::new(FakeLauncher {
            state: Arc::clone(&self.state),
        })
    }

    fn push(&self, behavior: Behavior) {
        self.lock().behaviors.push_back(behavior);
    }

    fn push_launch(&self, mode: LaunchMode) {
        self.lock().launch_modes.push_back(mode);
    }

    fn lock(&self) -> MutexGuard<'_, FakeState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn requests(&self) -> Vec<SearchRequest> {
        self.lock().requests.clone()
    }

    fn live(&self) -> usize {
        self.lock().live
    }
}

struct FakeLauncher {
    state: Arc<Mutex<FakeState>>,
}

impl EngineLauncher for FakeLauncher {
    fn launch(
        &self,
        _engine: EngineBinary,
        cancel: crate::run_jobs::Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mode = {
                let mut guard = lock(&state);
                guard
                    .launch_modes
                    .pop_front()
                    .unwrap_or(LaunchMode::Ready)
            };
            match mode {
                LaunchMode::Fail(error) => Err(error),
                LaunchMode::WaitCancel => {
                    cancel.cancelled().await;
                    Err(EngineError::Cancelled)
                }
                LaunchMode::Ready => {
                    let mut guard = lock(&state);
                    guard.created += 1;
                    guard.live += 1;
                    drop(guard);
                    Ok(Box::new(FakeSession {
                        state: Arc::clone(&state),
                        description: EngineDescription {
                            name: "Fake".into(),
                            author: "Tests".into(),
                            options: Vec::new(),
                        },
                        log: EngineLog::new(8),
                    }) as Box<dyn EngineSession>)
                }
            }
        })
    }
}

struct FakeSession {
    state: Arc<Mutex<FakeState>>,
    description: EngineDescription,
    log: EngineLog,
}

impl EngineSession for FakeSession {
    fn description(&self) -> &EngineDescription {
        &self.description
    }

    fn configure<'a>(
        &'a mut self,
        options: &'a [OptionValue],
    ) -> BoxFuture<'a, Result<(), EngineError>> {
        lock(&self.state).configured.push(options.to_vec());
        Box::pin(async { Ok(()) })
    }

    fn search<'a>(
        &'a mut self,
        request: SearchRequest,
        _cancel: crate::run_jobs::Cancel,
        mut on_line: LineSink,
    ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let behavior = {
                let mut guard = lock(&state);
                guard.requests.push(request.clone());
                guard.behaviors.pop_front().unwrap_or(Behavior::Reply(Vec::new()))
            };
            match behavior {
                Behavior::Fail(error) => Err(error),
                Behavior::Hang => std::future::pending().await,
                Behavior::Lie => Ok(SearchEnd {
                    best_move: BestMove::Illegal {
                        text: "e9e9".into(),
                    },
                    ponder: None,
                }),
                Behavior::Reply(lines) => reply(&request, lines, &mut on_line),
            }
        })
    }

    fn log(&self) -> EngineLog {
        self.log.clone()
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut guard = lock(&state);
            guard.live = guard.live.saturating_sub(1);
            guard.closed += 1;
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn request_position(request: &SearchRequest) -> Chess {
    let mut position = request.position.clone();
    for mv in &request.moves {
        position = position.clone().play(*mv).unwrap_or(position);
    }
    position
}

fn uci_move(position: &Chess, token: &str) -> Move {
    let parsed = UciMove::from_ascii(token.as_bytes()).unwrap();
    parsed.to_move(position).unwrap()
}

fn make_line(
    rank: u16,
    position: &Chess,
    line: &FakeLine,
) -> Option<SearchLine> {
    let mut current = position.clone();
    let mut pv = Vec::new();
    for token in &line.pv {
        let mv = UciMove::from_ascii(token.as_bytes()).ok()?.to_move(&current).ok()?;
        current = current.play(mv).ok()?;
        pv.push(mv);
    }
    Some(SearchLine {
        multipv: MultiPv::new(rank).unwrap_or_default(),
        depth: 10,
        seldepth: 10,
        nodes: 100,
        nps: 1000,
        hashfull: 0,
        tbhits: 0,
        time: Duration::from_millis(1),
        score: line.score,
        bound: crate::run_engine::ScoreBound::Exact,
        wdl: line.wdl,
        pv,
    })
}

fn reply(
    request: &SearchRequest,
    lines: Vec<FakeLine>,
    on_line: &mut LineSink,
) -> Result<SearchEnd, EngineError> {
    let position = request_position(request);
    let mut built = Vec::new();
    if lines.is_empty() {
        for (slot, mv) in position.legal_moves().into_iter().take(2).enumerate() {
            built.push(SearchLine {
                multipv: MultiPv::new(slot as u16 + 1).unwrap_or_default(),
                depth: 10,
                seldepth: 10,
                nodes: 100,
                nps: 1000,
                hashfull: 0,
                tbhits: 0,
                time: Duration::from_millis(1),
                score: Score::Centipawns(0),
                bound: crate::run_engine::ScoreBound::Exact,
                wdl: None,
                pv: vec![mv],
            });
        }
    } else {
        for (slot, line) in lines.iter().enumerate() {
            if let Some(parsed) = make_line(slot as u16 + 1, &position, line) {
                built.push(parsed);
            }
        }
    }
    for line in &built {
        on_line.call(line.clone());
    }
    let best_move = match built.first().and_then(|line| line.pv.first()).copied() {
        Some(mv) => BestMove::Move(mv),
        None => BestMove::None,
    };
    Ok(SearchEnd {
        best_move,
        ponder: None,
    })
}

fn line(score: i32, pv: &[&'static str]) -> FakeLine {
    FakeLine {
        score: Score::Centipawns(score),
        wdl: None,
        pv: pv.to_vec(),
    }
}

fn parsed_tree(pgn: &str) -> kingfisher_domain::game_tree::GameTree {
    parse_game(pgn).tree
}

fn review_request(tree: &kingfisher_domain::game_tree::GameTree) -> ReviewRequest {
    ReviewRequest::new(
        tree.clone(),
        Revision::from(0),
        ReviewEngine {
            binary: EngineBinary::new("/fake/engine"),
            options: Vec::new(),
        },
        ReviewLimit::Depth { plies: 2 },
        ReviewOptions::default(),
    )
}

async fn wait_finished(review: &GameReview) {
    for _ in 0..2000 {
        let snapshot = review.snapshot();
        if !snapshot.is_running() {
            return;
        }
        review.changed().await;
    }
    panic!("review did not finish");
}

async fn wait_live_zero(engine: &FakeEngine) {
    for _ in 0..2000 {
        if engine.live() == 0 {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("engine session was not closed");
}

#[tokio::test]
async fn empty_game_finishes_without_starting_an_engine() {
    let tree = parsed_tree("*");
    let engine = FakeEngine::new();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let snapshot = review.snapshot();
    assert_eq!(snapshot.status, ReviewStatus::Finished);
    assert_eq!(snapshot.progress, ReviewProgress { completed: 0, total: 0 });
    assert!(snapshot.report.as_ref().unwrap().moves.is_empty());
    assert!(snapshot.report.as_ref().unwrap().edits().is_empty());
    assert_eq!(engine.lock().created, 0);
}

#[tokio::test]
async fn report_rates_a_blunder_and_applies_edits_as_one_undo_step() {
    let tree = parsed_tree("1. e4 e5 *");
    let engine = FakeEngine::new();
    // Searched from the end: position after e5, after e4, then the root.
    engine.push(Behavior::Reply(vec![line(-500, &["g1f3"])]));
    engine.push(Behavior::Reply(vec![line(-500, &["g8f6"])]));
    engine.push(Behavior::Reply(vec![
        line(0, &["d2d4", "d7d5"]),
        line(-10, &["c2c4", "e7e5"]),
    ]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let snapshot = review.snapshot();
    let report = snapshot.report.as_ref().unwrap();
    assert_eq!(report.moves.len(), 2);
    assert_eq!(report.moves[0].quality, Some(MoveQuality::Blunder));
    assert_eq!(report.moves[0].best_move.as_deref(), Some("d4"));
    assert_eq!(report.moves[1].quality, None);
    assert!(report.rating.white_accuracy.is_some());
    assert!(report.rating.black_accuracy.is_some());
    assert_eq!(report.chart.points.len(), 2);
    assert!(!report.edits().is_empty());
    let requests = engine.requests();
    assert_eq!(requests.len(), 3);
    for request in &requests {
        assert_eq!(request.multipv.get(), 2);
        assert_eq!(request.limit, SearchLimit::Depth(2));
    }
    assert!(engine
        .lock()
        .configured
        .iter()
        .all(|options| options.iter().any(|option| matches!(
            option,
            OptionValue::Spin { name, value } if name == "MultiPV" && *value == 2
        ))));

    let mut editor = Editor::new(tree.clone());
    let applied = report.apply(&mut editor).unwrap();
    assert!(applied.changed);
    assert!(editor.revision() != Revision::from(0));
    assert!(editor.undo());
    assert_eq!(editor.revision().get(), 0);
    assert_eq!(editor.tree(), &tree);
    let changed_tree = {
        let applied = report.apply(&mut editor).unwrap();
        assert!(applied.changed);
        editor.tree().clone()
    };
    assert!(report.apply(&mut editor).is_err());
    let root_children = changed_tree.children(changed_tree.root()).unwrap();
    assert!(root_children.len() >= 2);
    let e4 = root_children[0];
    let node = changed_tree.node(e4).unwrap();
    assert!(node.glyphs().contains(&Glyph(4)));
    assert!(node.comments().iter().any(|comment| comment.contains("[%eval")));
}

#[tokio::test]
async fn only_mistakes_leaves_good_moves_unmarked() {
    let tree = parsed_tree("1. e4 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(100, &["g8f6"])]));
    engine.push(Behavior::Reply(vec![
        line(100, &["e2e4", "e7e5"]),
        line(-500, &["d2d4", "d7d5"]),
    ]));
    let mut request = review_request(&tree);
    request.options.only_mark_mistakes = true;
    request.options.add_evaluations = false;
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(request).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves[0].quality, Some(MoveQuality::Good));
    assert_eq!(report.rating.quality_count(shakmaty::Color::White, MoveQuality::Good), 1);
    assert!(report.edits().iter().all(|edit| matches!(edit, Edit::Attach { .. })));
}

#[tokio::test]
async fn terminal_final_position_is_not_searched() {
    let pgn = "1. f3 e5 2. g4 Qh4#";
    let tree = parsed_tree(pgn);
    let engine = FakeEngine::new();
    for _ in 0..4 {
        engine.push(Behavior::Reply(Vec::new()));
    }
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(engine.requests().len(), 4);
    assert_eq!(report.moves.len(), 4);
    assert!(report.moves[3].score_after.is_none());
    assert!(report.chart.points[3].terminal.is_some());
}

#[tokio::test]
async fn engine_crash_keeps_partial_results_and_resume_continues() {
    let tree = parsed_tree("1. e4 e5 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(-500, &["g1f3"])]));
    engine.push(Behavior::Fail(EngineError::Crashed {
        stderr: vec!["boom".into()],
        stdout: Vec::new(),
    }));
    engine.push(Behavior::Reply(vec![line(-500, &["g8f6"])]));
    engine.push(Behavior::Reply(vec![
        line(0, &["d2d4", "d7d5"]),
        line(-10, &["c2c4", "e7e5"]),
    ]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let failed = review.snapshot();
    assert!(matches!(failed.status, ReviewStatus::Failed(_)));
    assert!(failed.failure().is_some());
    assert_eq!(failed.progress.completed, 1);
    assert_eq!(failed.progress.total, 3);
    assert!(failed.can_continue());
    assert!(failed.report.is_none());
    assert!(!failed.partial.moves.is_empty());
    review.resume().unwrap();
    wait_finished(&review).await;
    let done = review.snapshot();
    assert_eq!(done.status, ReviewStatus::Finished);
    assert_eq!(done.progress.completed, 3);
    let report = done.report.unwrap();
    assert_eq!(report.moves[0].quality, Some(MoveQuality::Blunder));
    assert_eq!(engine.requests().len(), 4);
    assert!(matches!(
        review.resume(),
        Err(ReviewError::NothingToContinue)
    ));
}

#[tokio::test]
async fn engine_cancel_at_once_closes_the_process() {
    let tree = parsed_tree("1. e4 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Hang);
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    for _ in 0..2000 {
        if !engine.requests().is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    review.cancel();
    assert_eq!(review.snapshot().status, ReviewStatus::Cancelled);
    wait_live_zero(&engine).await;
    let (closed, created) = {
        let guard = engine.lock();
        (guard.closed, guard.created)
    };
    assert_eq!(closed, created);
    assert!(!review.is_running());
}

#[tokio::test]
async fn lying_engine_reports_invalid_evaluation() {
    let tree = parsed_tree("1. e4 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Lie);
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    assert_eq!(
        review.snapshot().status,
        ReviewStatus::Failed(ReviewFailure::InvalidEvaluation)
    );
}

#[tokio::test]
async fn starting_a_new_review_cancels_the_old_one() {
    let first_tree = parsed_tree("1. e4 *");
    let second_tree = parsed_tree("1. d4 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Hang);
    engine.push(Behavior::Reply(Vec::new()));
    engine.push(Behavior::Reply(Vec::new()));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&first_tree)).unwrap();
    for _ in 0..2000 {
        if !engine.requests().is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    review.start(review_request(&second_tree)).unwrap();
    wait_finished(&review).await;
    assert_eq!(review.snapshot().status, ReviewStatus::Finished);
    wait_live_zero(&engine).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves[0].san, "d4");
}

#[tokio::test]
async fn settings_round_trip_per_key_and_report_invalid_values() {
    let store = MemoryStore::new();
    let defaults = ReviewSettings::load(&store);
    assert!(defaults.replaced.is_empty());
    assert_eq!(defaults.settings.limit, ReviewLimit::Time { millis: 500 });
    let mut settings = defaults.settings.clone();
    settings.engine.binary = EngineBinary::new("/engines/stockfish");
    settings.engine.options = vec![OptionValue::Spin {
        name: "Hash".into(),
        value: 64,
    }];
    settings.limit = ReviewLimit::Nodes { nodes: 1000 };
    settings.options.only_mark_mistakes = true;
    settings.options.add_better_variation = false;
    settings.options.compare_with_book = false;
    settings.save(&store).unwrap();
    for key in [
        super::ENGINE_BINARY_KEY,
        super::ENGINE_OPTIONS_KEY,
        super::LIMIT_KEY,
        super::ONLY_MISTAKES_KEY,
        super::ADD_VARIATION_KEY,
        super::ADD_EVALUATIONS_KEY,
        super::OVERWRITE_MARKS_KEY,
        super::COMPARE_WITH_BOOK_KEY,
    ] {
        assert!(store.read(key).is_some(), "{key}");
    }
    let loaded = ReviewSettings::load(&store);
    assert!(loaded.replaced.is_empty());
    assert_eq!(loaded.settings, settings);
    store
        .write(super::LIMIT_KEY, r#"{"kind":"depth","value":0}"#)
        .unwrap();
    store.write(super::ONLY_MISTAKES_KEY, "{").unwrap();
    store
        .write(super::ENGINE_OPTIONS_KEY, r#"[{"Spin":{"name":"Hash","value":"x"}}]"#)
        .unwrap();
    let broken = ReviewSettings::load(&store);
    assert_eq!(
        broken.replaced,
        vec![
            ReviewSettingName::EngineOptions,
            ReviewSettingName::Limit,
            ReviewSettingName::OnlyMarkMistakes,
        ]
    );
    assert_eq!(broken.settings.limit, ReviewLimit::Time { millis: 500 });
    assert!(!broken.settings.options.only_mark_mistakes);
}

#[tokio::test]
async fn request_validation_reports_typed_errors() {
    let tree = parsed_tree("1. e4 *");
    let mut request = review_request(&tree);
    request.limit = ReviewLimit::Depth { plies: 0 };
    assert_eq!(
        GameReview::new(FakeEngine::new().launcher(), &Handle::current())
            .start(request.clone())
            .unwrap_err(),
        ReviewError::InvalidLimit
    );
    request.limit = ReviewLimit::Depth { plies: 2 };
    request.engine.binary = EngineBinary::new("");
    assert_eq!(
        GameReview::new(FakeEngine::new().launcher(), &Handle::current())
            .start(request.clone())
            .unwrap_err(),
        ReviewError::EmptyEngine
    );
    request.engine.binary = EngineBinary::new("/fake");
    request.engine.options = vec![OptionValue::String {
        name: "Bad\nName".into(),
        value: String::new(),
    }];
    assert_eq!(
        GameReview::new(FakeEngine::new().launcher(), &Handle::current())
            .start(request.clone())
            .unwrap_err(),
        ReviewError::InvalidOption {
            name: "Bad\nName".into()
        }
    );
}

#[test]
fn review_limit_converts_only_positive_values() {
    assert_eq!(ReviewLimit::Depth { plies: 0 }.to_search_limit(), None);
    assert_eq!(
        ReviewLimit::Time { millis: 10 }.to_search_limit(),
        Some(SearchLimit::MoveTime(Duration::from_millis(10)))
    );
    assert_eq!(
        ReviewLimit::Depth { plies: 3 }.to_search_limit(),
        Some(SearchLimit::Depth(3))
    );
    assert_eq!(
        ReviewLimit::Nodes { nodes: 9 }.to_search_limit(),
        Some(SearchLimit::Nodes(9))
    );
    assert!(!ReviewLimit::Time { millis: 0 }.is_valid());
    assert!(ReviewLimit::Time { millis: 0 }.to_search_limit().is_none());
}
