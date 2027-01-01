#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests drive review jobs on a Tokio runtime"
)]

use crate::run_engine::EngineId;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::future::BoxFuture;
use kingfisher_domain::edit_tree::{Edit, Revision};
use kingfisher_domain::game_tree::{GameTree, Glyph, StartPosition, Step};
use kingfisher_domain::name_opening::find_opening;
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::position_score::{Score, Wdl};
use kingfisher_domain::rate_moves::MoveQuality;
use kingfisher_domain::read_comment::read as read_comment;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move, Position};
use tokio::runtime::Handle;

use crate::edit_game::EditedGame;
use crate::remember_choice::{ChoiceStore, MemoryStore};
use crate::review_game::{
    GameReview, ReportFit, ReviewEngine, ReviewError, ReviewFailure, ReviewLimit, ReviewOptions,
    ReviewProgress, ReviewRequest, ReviewSettingName, ReviewSettings, ReviewStatus,
};
use crate::run_engine::{
    BestMove, EngineBinary, EngineDescription, EngineError, EngineLauncher, EngineLog,
    EngineSession, LineSink, MultiPv, OptionValue, SearchEnd, SearchLimit, SearchLine,
    SearchRequest,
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
    RawLine { score: i32, pv: Vec<Move> },
    IgnoreSearchmoves,
    Fail(EngineError),
    Hang,
    Lie,
    Panic,
}

#[derive(Clone, Debug)]
enum ConfigureMode {
    Ready,
    Fail(EngineError),
    Hang,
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
    restricted_behaviors: VecDeque<Behavior>,
    launch_modes: VecDeque<LaunchMode>,
    configure_modes: VecDeque<ConfigureMode>,
    launch_calls: usize,
}

struct FakeEngine {
    state: Arc<Mutex<FakeState>>,
}

impl FakeEngine {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeState::default())),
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

    fn push_restricted(&self, behavior: Behavior) {
        self.lock().restricted_behaviors.push_back(behavior);
    }

    fn push_launch(&self, mode: LaunchMode) {
        self.lock().launch_modes.push_back(mode);
    }

    fn push_configure(&self, mode: ConfigureMode) {
        self.lock().configure_modes.push_back(mode);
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

    fn launch_calls(&self) -> usize {
        self.lock().launch_calls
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
                guard.launch_calls += 1;
                guard.launch_modes.pop_front().unwrap_or(LaunchMode::Ready)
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
                        closed: false,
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
    closed: bool,
}

impl Drop for FakeSession {
    fn drop(&mut self) {
        if !self.closed {
            let mut guard = lock(&self.state);
            guard.live = guard.live.saturating_sub(1);
            guard.closed += 1;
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
        let mode = {
            let mut guard = lock(&self.state);
            guard.configured.push(options.to_vec());
            guard
                .configure_modes
                .pop_front()
                .unwrap_or(ConfigureMode::Ready)
        };
        Box::pin(async move {
            match mode {
                ConfigureMode::Ready => Ok(()),
                ConfigureMode::Fail(error) => Err(error),
                ConfigureMode::Hang => std::future::pending().await,
            }
        })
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
                next_behavior(&request, &mut guard)
            };
            perform_behavior(behavior, &request, &mut on_line).await
        })
    }

    fn log(&self) -> EngineLog {
        self.log.clone()
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        let state = Arc::clone(&self.state);
        Box::pin(async move {
            let mut this = self;
            this.closed = true;
            let mut guard = lock(&state);
            guard.live = guard.live.saturating_sub(1);
            guard.closed += 1;
        })
    }
}

fn next_behavior(request: &SearchRequest, guard: &mut FakeState) -> Behavior {
    if request.searchmoves.is_empty() {
        guard
            .behaviors
            .pop_front()
            .unwrap_or(Behavior::Reply(Vec::new()))
    } else {
        guard
            .restricted_behaviors
            .pop_front()
            .unwrap_or(Behavior::IgnoreSearchmoves)
    }
}

async fn perform_behavior(
    behavior: Behavior,
    request: &SearchRequest,
    on_line: &mut LineSink,
) -> Result<SearchEnd, EngineError> {
    match behavior {
        Behavior::Fail(error) => Err(error),
        Behavior::Hang => std::future::pending().await,
        Behavior::Panic => panic!("fake engine panicked"),
        Behavior::Lie => Ok(SearchEnd {
            best_move: BestMove::Illegal {
                text: "e9e9".into(),
            },
            ponder: None,
        }),
        Behavior::IgnoreSearchmoves => ignore_searchmoves(request, on_line),
        Behavior::Reply(lines) => reply(request, &lines, on_line),
        Behavior::RawLine { score, pv } => raw_line(request, score, pv, on_line),
    }
}

fn raw_line(
    request: &SearchRequest,
    score: i32,
    pv: Vec<Move>,
    on_line: &mut LineSink,
) -> Result<SearchEnd, EngineError> {
    on_line.call(SearchLine {
        multipv: MultiPv::new(1).unwrap_or_default(),
        depth: 10,
        seldepth: 10,
        nodes: 100,
        nps: 1000,
        hashfull: 0,
        tbhits: 0,
        time: Duration::from_millis(1),
        score: Score::Centipawns(score),
        bound: crate::run_engine::ScoreBound::Exact,
        wdl: None,
        pv,
    });
    let position = request_position(request);
    let best = position
        .legal_moves()
        .into_iter()
        .next()
        .map_or(BestMove::None, BestMove::Move);
    Ok(SearchEnd {
        best_move: best,
        ponder: None,
    })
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

fn make_line(rank: u16, position: &Chess, line: &FakeLine) -> Option<SearchLine> {
    let mut current = position.clone();
    let mut pv = Vec::new();
    for token in &line.pv {
        let mv = UciMove::from_ascii(token.as_bytes())
            .ok()?
            .to_move(&current)
            .ok()?;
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

fn ignore_searchmoves(
    request: &SearchRequest,
    on_line: &mut LineSink,
) -> Result<SearchEnd, EngineError> {
    let position = request_position(request);
    let mv = position
        .legal_moves()
        .into_iter()
        .find(|mv| !request.searchmoves.contains(mv));
    let Some(mv) = mv else {
        return Ok(SearchEnd {
            best_move: BestMove::None,
            ponder: None,
        });
    };
    on_line.call(SearchLine {
        multipv: MultiPv::default(),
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
    Ok(SearchEnd {
        best_move: BestMove::Move(mv),
        ponder: None,
    })
}

fn reply(
    request: &SearchRequest,
    lines: &[FakeLine],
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
    ReviewRequest {
        tree: tree.clone(),
        revision: Revision::from(0),
        engine: ReviewEngine {
            binary: EngineBinary::new("/fake/engine"),
            options: Vec::new(),
        },
        limit: ReviewLimit::Depth { plies: 2 },
        options: ReviewOptions::default(),
    }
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
    assert_eq!(
        snapshot.progress,
        ReviewProgress {
            completed: 0,
            total: 0
        }
    );
    assert!(snapshot.report.as_ref().unwrap().moves.is_empty());
    assert!(snapshot.report.as_ref().unwrap().edits.is_empty());
    assert_eq!(engine.lock().created, 0);
}

fn blunder_engine() -> FakeEngine {
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(-500, &["g1f3"])]));
    engine.push(Behavior::Reply(vec![line(-500, &["g8f6"])]));
    engine.push(Behavior::Reply(vec![
        line(0, &["d2d4", "d7d5"]),
        line(-10, &["c2c4", "e7e5"]),
    ]));
    engine
}

fn assert_blunder_moves(report: &super::GameReport) {
    assert_eq!(report.moves.len(), 2);
    assert_eq!(report.moves[0].quality, Some(MoveQuality::Blunder));
    assert_eq!(report.moves[0].best_move.as_deref(), Some("d4"));
    assert_eq!(report.moves[1].quality, None);
}

fn assert_blunder_totals(report: &super::GameReport) {
    assert!(report.rating.white_accuracy.is_some());
    assert!(report.rating.black_accuracy.is_some());
    assert_eq!(report.chart.points.len(), 2);
    assert!(!report.edits.is_empty());
    assert!(!report.phases.is_empty());
    assert_eq!(
        report.phases.iter().map(|phase| phase.plies).sum::<usize>(),
        2
    );
}

#[tokio::test]
async fn report_rates_a_blunder_and_applies_edits_as_one_undo_step() {
    let tree = parsed_tree("1. e4 e5 *");
    let engine = blunder_engine();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let snapshot = review.snapshot();
    let report = snapshot.report.as_ref().unwrap();
    assert_blunder_moves(report);
    assert_blunder_totals(report);
    let requests = engine.requests();
    assert_eq!(requests.len(), 4);
    for request in &requests {
        assert_eq!(request.multipv.get(), 2);
        assert_eq!(request.limit, SearchLimit::Depth(2));
    }
    let has_multipv = engine.lock().configured.iter().all(|options| {
        options.iter().any(|option| {
            matches!(
                option,
                OptionValue::Spin { name, value } if name == "MultiPV" && *value == 2
            )
        })
    });
    assert!(has_multipv);
    let mut editor = EditedGame::from_tree(tree.clone());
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
    assert!(matches!(
        report.apply(&mut editor),
        Err(ReviewError::GameChanged)
    ));
    let root_children = changed_tree.children(changed_tree.root()).unwrap();
    assert!(root_children.len() >= 2);
    let e4 = root_children[0];
    let node = changed_tree.node(e4).unwrap();
    assert!(node.glyphs().contains(&Glyph(4)));
    assert!(
        node.comments()
            .iter()
            .any(|comment| comment.contains("[%eval"))
    );
}

#[tokio::test]
async fn a_report_fits_only_the_reviewed_game_and_names_its_own_changes() {
    let mut game = EditedGame::from_tree(parsed_tree("1. e4 e5 *"));
    let engine = blunder_engine();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    assert_eq!(review.apply_report(&mut game), Err(ReviewError::NoReport));
    review.start(review_request(game.tree())).unwrap();
    assert_eq!(review.snapshot().report_fit(game.revision()), None);
    wait_finished(&review).await;
    let fit = |review: &GameReview, game: &EditedGame| {
        review.snapshot().report_fit(game.revision()).unwrap()
    };
    assert_eq!(fit(&review, &game), ReportFit::Current);
    let changed = review.changed();
    assert!(review.apply_report(&mut game).unwrap().changed);
    changed.await;
    assert_eq!(fit(&review, &game), ReportFit::Applied);
    assert_eq!(
        review.apply_report(&mut game),
        Err(ReviewError::GameChanged)
    );
    assert_eq!(fit(&review, &game), ReportFit::Applied);
    game.set_tag("Event", "Changed").unwrap();
    assert_eq!(fit(&review, &game), ReportFit::Outdated);
    assert!(game.undo());
    assert_eq!(fit(&review, &game), ReportFit::Applied);
    assert!(game.undo());
    assert_eq!(fit(&review, &game), ReportFit::Current);
    // A new run forgets what became of the old report.
    review.apply_report(&mut game).unwrap();
    let mut again = review_request(game.tree());
    again.revision = game.revision();
    review.start(again).unwrap();
    assert_eq!(review.snapshot().applied, None);
}

#[tokio::test]
async fn a_shutdown_ends_only_after_the_engine_closed() {
    let engine = FakeEngine::new();
    engine.push(Behavior::Hang);
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review
        .start(review_request(&parsed_tree("1. e4 *")))
        .unwrap();
    while engine.requests().is_empty() {
        tokio::task::yield_now().await;
    }
    assert_eq!(engine.live(), 1);
    review.shutdown().await;
    assert_eq!(engine.live(), 0);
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
    assert_eq!(
        report
            .rating
            .quality_count(shakmaty::Color::White, MoveQuality::Good),
        1
    );
    assert!(
        report
            .edits
            .iter()
            .all(|edit| matches!(edit, Edit::Attach { .. }))
    );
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
    assert_eq!(report.moves[3].score_after, Some(Score::Mate(-1)));
    assert_eq!(report.chart.points[3].score, Some(Score::Mate(-1)));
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
    assert!(
        failed.partial.moves.is_empty(),
        "one position says nothing about a move"
    );
    review.resume().unwrap();
    wait_finished(&review).await;
    let done = review.snapshot();
    assert_eq!(done.status, ReviewStatus::Finished);
    assert_eq!(done.progress.completed, 3);
    let report = done.report.unwrap();
    assert_eq!(report.moves[0].quality, Some(MoveQuality::Blunder));
    assert_eq!(engine.requests().len(), 5);
    assert!(matches!(
        review.resume(),
        Err(ReviewError::NothingToContinue)
    ));
}

#[tokio::test]
async fn partial_results_hold_only_the_moves_already_judged() {
    let tree = parsed_tree("1. e4 e5 2. Nf3 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(-500, &["b8c6"])]));
    engine.push(Behavior::Reply(vec![line(-500, &["g1f3"])]));
    engine.push(Behavior::Fail(EngineError::Crashed {
        stderr: Vec::new(),
        stdout: Vec::new(),
    }));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let failed = review.snapshot();
    assert_eq!(failed.progress.completed, 2);
    assert_eq!(failed.partial.moves.len(), 1);
    assert!(failed.partial.moves[0].accuracy.is_some());
}

#[tokio::test]
async fn a_position_found_later_still_changes_the_mark_of_the_move_after_next() {
    let tree = parsed_tree("1. e4 e5 2. Nf3 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(0, &["b8c6"])]));
    engine.push(Behavior::Reply(vec![
        line(0, &["g1f3"]),
        line(-500, &["d2d4"]),
    ]));
    engine.push(Behavior::Reply(vec![line(-300, &["e7e5"])]));
    engine.push(Behavior::Fail(EngineError::Crashed {
        stderr: Vec::new(),
        stdout: Vec::new(),
    }));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let partial = review.snapshot().partial;
    assert_eq!(partial.moves.len(), 2);
    assert_eq!(
        partial.moves[1].quality,
        Some(MoveQuality::Good),
        "the only move that holds after an inaccuracy of the opponent"
    );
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

#[test]
fn settings_round_trip_per_key_and_report_invalid_values() {
    let store = MemoryStore::new();
    let defaults = ReviewSettings::load(&store);
    assert!(defaults.replaced.is_empty());
    assert_eq!(defaults.settings.limit, ReviewLimit::Time { millis: 500 });
    assert!(defaults.settings.engine.is_none());
    let mut settings = ReviewSettings::default();
    assert_eq!(settings, defaults.settings);
    settings.engine = Some(EngineId::new("stockfish-16"));
    settings.limit = ReviewLimit::Nodes { nodes: 1000 };
    settings.options.only_mark_mistakes = true;
    settings.options.add_better_variation = false;
    settings.options.compare_with_book = false;
    settings.save(&store).unwrap();
    assert_all_keys_present(&store);
    let loaded = ReviewSettings::load(&store);
    assert!(loaded.replaced.is_empty());
    assert_eq!(loaded.settings, settings);
}

#[test]
fn a_removed_engine_gives_way_to_the_first_installed_one() {
    let installed = [EngineId::new("a"), EngineId::new("b")];
    let choose = |remembered: Option<&str>, installed: &[EngineId]| {
        let settings = ReviewSettings {
            engine: remembered.map(EngineId::new),
            limit: ReviewLimit::Nodes { nodes: 7 },
            ..ReviewSettings::default()
        };
        let chosen = settings.for_installed(installed.iter());
        assert_eq!(chosen.limit, ReviewLimit::Nodes { nodes: 7 });
        chosen.engine
    };
    assert_eq!(choose(Some("b"), &installed), Some(EngineId::new("b")));
    assert_eq!(choose(Some("gone"), &installed), Some(EngineId::new("a")));
    assert_eq!(choose(None, &installed), Some(EngineId::new("a")));
    assert_eq!(choose(Some("b"), &[]), None);
}

fn assert_all_keys_present(store: &MemoryStore) {
    for key in [
        super::ENGINE_KEY,
        super::LIMIT_KEY,
        super::ONLY_MISTAKES_KEY,
        super::ADD_VARIATION_KEY,
        super::ADD_EVALUATIONS_KEY,
        super::OVERWRITE_MARKS_KEY,
        super::COMPARE_WITH_BOOK_KEY,
    ] {
        assert!(store.read(key).is_some(), "{key}");
    }
}

#[test]
fn invalid_stored_settings_are_replaced_and_reported_once() {
    let store = MemoryStore::new();
    let defaults = ReviewSettings::default();
    defaults.save(&store).unwrap();
    store
        .write(super::LIMIT_KEY, r#"{"kind":"depth","value":0}"#)
        .unwrap();
    store.write(super::ONLY_MISTAKES_KEY, "{").unwrap();
    store.write(super::ENGINE_KEY, "true").unwrap();
    let broken = ReviewSettings::load(&store);
    assert_eq!(
        broken.replaced,
        vec![
            ReviewSettingName::Engine,
            ReviewSettingName::Limit,
            ReviewSettingName::OnlyMarkMistakes,
        ]
    );
    assert!(broken.settings.engine.is_none());
    assert_eq!(broken.settings.limit, ReviewLimit::Time { millis: 500 });
    assert!(!broken.settings.options.only_mark_mistakes);
}

#[test]
fn a_stored_engine_needs_a_usable_id() {
    let longest = "x".repeat(256);
    for (id, usable) in [
        ("stockfish", true),
        (longest.as_str(), true),
        ("", false),
        ("  ", false),
        ("x\u{7}", false),
        (&format!("{longest}x"), false),
    ] {
        let store = MemoryStore::new();
        let stored = serde_json::to_string(id).unwrap();
        store.write(super::ENGINE_KEY, &stored).unwrap();
        let load = ReviewSettings::load(&store);
        assert_eq!(load.settings.engine.is_some(), usable, "{id:?}");
        assert_eq!(load.replaced.is_empty(), usable, "{id:?}");
    }
}

#[tokio::test]
async fn request_validation_reports_typed_errors() {
    let tree = parsed_tree("1. e4 *");
    let runtime = Handle::current();
    let mut request = review_request(&tree);
    request.limit = ReviewLimit::Depth { plies: 0 };
    let mut review = GameReview::new(FakeEngine::new().launcher(), &runtime);
    assert_eq!(
        review.start(request).unwrap_err(),
        ReviewError::InvalidLimit
    );
    let mut request = review_request(&tree);
    request.engine.binary = EngineBinary::new("");
    assert_eq!(review.start(request).unwrap_err(), ReviewError::EmptyEngine);
    let mut request = review_request(&tree);
    request.engine.options = vec![OptionValue::String {
        name: "Bad\nName".into(),
        value: String::new(),
    }];
    assert_eq!(
        review.start(request).unwrap_err(),
        ReviewError::InvalidOption {
            name: "Bad\nName".into()
        }
    );
    let mut request = review_request(&tree);
    request.engine.binary.arguments = vec!["a\nb".into()];
    assert_eq!(
        review.start(request).unwrap_err(),
        ReviewError::InvalidOption {
            name: String::new()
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

fn add_uci_to_end(tree: &mut GameTree, token: &str) {
    let parent = tree.main_line().last().unwrap();
    let position = tree.node(parent).unwrap().position().clone();
    let parsed = UciMove::from_ascii(token.as_bytes()).unwrap();
    let mv = parsed.to_move(&position).unwrap();
    tree.add_step(parent, Step::Move(mv)).unwrap();
}

#[tokio::test]
async fn game_from_fen_sends_the_fen_start_position() {
    let start = StartPosition::from_fen("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1").unwrap();
    let start_position = start.position().clone();
    let mut tree = GameTree::new(start);
    add_uci_to_end(&mut tree, "e2e4");
    let engine = FakeEngine::new();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    assert_eq!(review.snapshot().status, ReviewStatus::Finished);
    let requests = engine.requests();
    assert_eq!(requests.len(), 2);
    assert!(
        requests
            .iter()
            .all(|request| request.position == start_position)
    );
    assert_eq!(requests[0].moves.len(), 1);
    assert!(requests[1].moves.is_empty());
}

#[tokio::test]
async fn chess960_castling_is_kept_in_the_search_request() {
    let fen = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
    let start = StartPosition::from_fen_with_mode(fen, CastlingMode::Chess960).unwrap();
    let position = start.position().clone();
    let castle = position
        .legal_moves()
        .into_iter()
        .find(|mv| matches!(mv, Move::Castle { .. }))
        .unwrap();
    let mut tree = GameTree::new(start);
    tree.add_step(tree.root(), Step::Move(castle)).unwrap();
    let engine = FakeEngine::new();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    assert_eq!(review.snapshot().status, ReviewStatus::Finished);
    let requests = engine.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].moves, vec![castle]);
}

#[tokio::test]
async fn null_moves_are_reported_without_breaking_the_search_path() {
    let mut tree = GameTree::new(StartPosition::standard());
    add_uci_to_end(&mut tree, "e2e4");
    let parent = tree.main_line().last().unwrap();
    tree.add_step(parent, Step::Null).unwrap();
    add_uci_to_end(&mut tree, "d2d4");
    let after_null = tree
        .node(tree.main_line().nth(2).unwrap())
        .unwrap()
        .position()
        .clone();
    let engine = FakeEngine::new();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves.len(), 3);
    assert!(report.moves[1].is_null);
    assert_eq!(report.moves[1].quality, None);
    let requests = engine.requests();
    assert!(
        requests
            .iter()
            .any(|request| request.moves.is_empty() && request.position == after_null)
    );
}

#[tokio::test]
async fn variations_deeper_than_the_main_line_are_preserved() {
    let tree = parsed_tree("1. e4 e5 (1... c5 2. Nf3 d6) 2. Nf3 *");
    let before = tree.descendants(tree.root()).unwrap().count();
    let mut editor = EditedGame::from_tree(tree);
    let engine = FakeEngine::new();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(editor.tree())).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves.len(), 3);
    report.apply(&mut editor).unwrap();
    assert_eq!(
        editor
            .tree()
            .descendants(editor.tree().root())
            .unwrap()
            .count(),
        before
    );
    let e4 = editor.tree().children(editor.tree().root()).unwrap()[0];
    let children = editor.tree().children(e4).unwrap();
    assert_eq!(children.len(), 2);
    assert_eq!(editor.tree().children(children[1]).unwrap().len(), 1);
}

#[tokio::test]
async fn launch_failure_is_reported_without_a_running_engine() {
    let tree = parsed_tree("1. e4 *");
    let engine = FakeEngine::new();
    engine.push_launch(LaunchMode::Fail(EngineError::NotAnEngine));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    assert_eq!(
        review.snapshot().status,
        ReviewStatus::Failed(ReviewFailure::Engine(EngineError::NotAnEngine))
    );
    assert_eq!(engine.lock().created, 0);
}

#[tokio::test]
async fn cancel_during_launch_leaves_no_session() {
    let tree = parsed_tree("1. e4 *");
    let engine = FakeEngine::new();
    engine.push_launch(LaunchMode::WaitCancel);
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_launch_started(&engine).await;
    review.cancel();
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    wait_live_zero(&engine).await;
    assert_eq!(review.snapshot().status, ReviewStatus::Cancelled);
    assert_eq!(engine.lock().created, 0);
}

#[tokio::test]
async fn configure_failure_is_reported_and_closes_the_session() {
    let tree = parsed_tree("1. e4 *");
    let engine = FakeEngine::new();
    engine.push_configure(ConfigureMode::Fail(EngineError::NotAnEngine));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    assert_eq!(
        review.snapshot().status,
        ReviewStatus::Failed(ReviewFailure::Engine(EngineError::NotAnEngine))
    );
    wait_live_zero(&engine).await;
}

#[tokio::test]
async fn cancel_during_configure_closes_the_session() {
    let tree = parsed_tree("1. e4 *");
    let engine = FakeEngine::new();
    engine.push_configure(ConfigureMode::Hang);
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_created(&engine, 1).await;
    review.cancel();
    wait_live_zero(&engine).await;
    assert_eq!(review.snapshot().status, ReviewStatus::Cancelled);
}

async fn wait_launch_started(engine: &FakeEngine) {
    for _ in 0..2000 {
        if engine.launch_calls() > 0 {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("launch was not called");
}

async fn wait_created(engine: &FakeEngine, count: usize) {
    for _ in 0..2000 {
        if engine.lock().created >= count {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("session was not created");
}

#[tokio::test]
async fn engine_panic_is_reported_as_a_failed_job() {
    let tree = parsed_tree("1. e4 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Panic);
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    assert_eq!(
        review.snapshot().status,
        ReviewStatus::Failed(ReviewFailure::JobFailed)
    );
    wait_live_zero(&engine).await;
}

#[tokio::test]
async fn two_reviews_run_independently_at_the_same_time() {
    let first_tree = parsed_tree("1. e4 e5 *");
    let second_tree = parsed_tree("1. d4 d5 *");
    let first = FakeEngine::new();
    let second = FakeEngine::new();
    let runtime = Handle::current();
    let mut first_review = GameReview::new(first.launcher(), &runtime);
    let mut second_review = GameReview::new(second.launcher(), &runtime);
    first_review.start(review_request(&first_tree)).unwrap();
    second_review.start(review_request(&second_tree)).unwrap();
    wait_finished(&first_review).await;
    wait_finished(&second_review).await;
    let first_report = first_review.snapshot().report.unwrap();
    let second_report = second_review.snapshot().report.unwrap();
    assert_eq!(first_report.moves[0].san, "e4");
    assert_eq!(second_report.moves[0].san, "d4");
    assert_eq!(first.requests().len(), 3);
    assert_eq!(second.requests().len(), 3);
}

#[tokio::test]
async fn overwriting_marks_replaces_old_glyphs_and_keeps_comment_text() {
    let tree = parsed_tree("1. e4! {hello [%eval 2.00]} e5 *");
    let node_before = tree.main_line().nth(1).unwrap();
    assert!(tree.node(node_before).unwrap().glyphs().contains(&Glyph(1)));
    let engine = blunder_engine();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    let mut request = review_request(&tree);
    request.options.overwrite_earlier_marks = true;
    request.options.compare_with_book = false;
    request.options.add_better_variation = false;
    review.start(request).unwrap();
    wait_finished(&review).await;
    let mut editor = EditedGame::from_tree(tree);
    review
        .snapshot()
        .report
        .unwrap()
        .apply(&mut editor)
        .unwrap();
    let node = editor.tree().node(node_before).unwrap();
    assert!(node.glyphs().contains(&Glyph(4)));
    assert!(!node.glyphs().contains(&Glyph(1)));
    let comment = node.comments().join(" ");
    assert!(comment.contains("hello"));
    assert_eq!(read_comment(&comment).eval, Some(Score::Centipawns(-500)));
}

#[tokio::test]
async fn earlier_marks_stay_without_overwrite() {
    let tree = parsed_tree("1. e4! {hello [%eval 2.00]} e5 *");
    let node_before = tree.main_line().nth(1).unwrap();
    let engine = blunder_engine();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    let mut request = review_request(&tree);
    request.options.overwrite_earlier_marks = false;
    request.options.compare_with_book = false;
    request.options.add_better_variation = false;
    review.start(request).unwrap();
    wait_finished(&review).await;
    let mut editor = EditedGame::from_tree(tree);
    review
        .snapshot()
        .report
        .unwrap()
        .apply(&mut editor)
        .unwrap();
    let node = editor.tree().node(node_before).unwrap();
    assert!(node.glyphs().contains(&Glyph(1)));
    assert!(!node.glyphs().contains(&Glyph(4)));
    assert_eq!(
        read_comment(&node.comments().join(" ")).eval,
        Some(Score::Centipawns(200))
    );
}

#[tokio::test]
async fn comparing_with_the_book_marks_the_exit_move() {
    let tree = parsed_tree("1. e4 e5 2. Ke2 Nc6 *");
    let engine = FakeEngine::new();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    let positions: Vec<Chess> = tree
        .main_line()
        .map(|id| tree.node(id).unwrap().position().clone())
        .collect();
    let expected_ply = positions
        .iter()
        .rposition(|position| find_opening(position).is_some())
        .unwrap();
    let exit = report.opening_left.unwrap();
    assert_eq!(exit.ply, expected_ply);
    assert_eq!(
        exit.move_number,
        u32::try_from(expected_ply / 2 + 1).unwrap()
    );
    let mut editor = EditedGame::from_tree(tree);
    report.apply(&mut editor).unwrap();
    let has_novelty = editor
        .tree()
        .descendants(editor.tree().root())
        .unwrap()
        .any(|id| {
            editor
                .tree()
                .node(id)
                .unwrap()
                .glyphs()
                .contains(&Glyph(146))
        });
    assert!(!has_novelty);
}

#[tokio::test]
async fn not_comparing_with_the_book_reports_no_opening_exit() {
    let tree = parsed_tree("1. e4 e5 2. Ke2 Nc6 *");
    let engine = FakeEngine::new();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    let mut request = review_request(&tree);
    request.options.compare_with_book = false;
    review.start(request).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert!(report.opening_left.is_none());
    let mut editor = EditedGame::from_tree(tree);
    report.apply(&mut editor).unwrap();
    let has_novelty = editor
        .tree()
        .descendants(editor.tree().root())
        .unwrap()
        .any(|id| {
            editor
                .tree()
                .node(id)
                .unwrap()
                .glyphs()
                .contains(&Glyph(146))
        });
    assert!(!has_novelty);
}

#[tokio::test]
async fn six_hundred_plies_are_reviewed_from_end_to_start() {
    let mut tree = GameTree::new(StartPosition::standard());
    for _ in 0..150 {
        for token in ["g1f3", "g8f6", "f3g1", "f6g8"] {
            add_uci_to_end(&mut tree, token);
        }
    }
    let engine = FakeEngine::new();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let snapshot = review.snapshot();
    assert_eq!(snapshot.progress.completed, 601);
    assert_eq!(snapshot.progress.total, 601);
    let report = snapshot.report.unwrap();
    assert_eq!(report.moves.len(), 600);
    assert_eq!(report.chart.points.len(), 600);
    assert_eq!(engine.requests().len(), 601);
}

#[tokio::test]
async fn engine_lines_with_illegal_moves_are_rejected() {
    let tree = parsed_tree("1. e4 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::RawLine {
        score: 10,
        pv: vec![Move::Normal {
            role: shakmaty::Role::Queen,
            from: shakmaty::Square::A1,
            capture: None,
            to: shakmaty::Square::A8,
            promotion: None,
        }],
    });
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    assert_eq!(
        review.snapshot().status,
        ReviewStatus::Failed(ReviewFailure::InvalidEvaluation)
    );
}

#[tokio::test]
async fn dubious_move_gets_a_better_variation() {
    let tree = parsed_tree("1. e4 e5 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(-80, &["g1f3"])]));
    engine.push(Behavior::Reply(vec![line(-80, &["g8f6"])]));
    engine.push(Behavior::Reply(vec![
        line(0, &["d2d4", "d7d5"]),
        line(-80, &["c2c4", "e7e5"]),
    ]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    let mut request = review_request(&tree);
    request.options.compare_with_book = false;
    review.start(request).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves[0].quality, Some(MoveQuality::Dubious));
    let mut editor = EditedGame::from_tree(tree);
    report.apply(&mut editor).unwrap();
    let children = editor.tree().children(editor.tree().root()).unwrap();
    assert_eq!(children.len(), 2);
    let second = children[1];
    assert_eq!(
        editor.tree().node(second).and_then(|node| node.step()),
        Some(Step::Move(move_from_test("d2d4")))
    );
}

fn move_from_test(token: &str) -> Move {
    let position = Chess::default();
    UciMove::from_ascii(token.as_bytes())
        .unwrap()
        .to_move(&position)
        .unwrap()
}

#[tokio::test]
async fn existing_best_variation_is_not_added_twice() {
    let tree = parsed_tree("1. e4 (1. d4 d5) e5 *");
    let engine = blunder_engine();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    let mut request = review_request(&tree);
    request.options.compare_with_book = false;
    review.start(request).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves[0].quality, Some(MoveQuality::Blunder));
    let mut editor = EditedGame::from_tree(tree);
    report.apply(&mut editor).unwrap();
    assert_eq!(
        editor.tree().children(editor.tree().root()).unwrap().len(),
        2
    );
}

#[tokio::test]
async fn an_existing_novelty_glyph_is_not_added_again() {
    let tree = parsed_tree("1. e4 e5 2. Ke2 Nc6 $146 *");
    let exit_node = tree.main_line().nth(4).unwrap();
    assert!(tree.node(exit_node).unwrap().glyphs().contains(&Glyph(146)));
    let engine = FakeEngine::new();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert!(report.opening_left.is_some());
    let mut editor = EditedGame::from_tree(tree);
    report.apply(&mut editor).unwrap();
    let glyphs = editor.tree().node(exit_node).unwrap().glyphs();
    assert_eq!(
        glyphs.iter().filter(|glyph| **glyph == Glyph(146)).count(),
        1
    );
}

#[tokio::test]
async fn comment_without_eval_gets_the_eval_prepended() {
    let tree = parsed_tree("1. e4 {hello} e5 *");
    let engine = blunder_engine();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    let mut request = review_request(&tree);
    request.options.compare_with_book = false;
    request.options.add_better_variation = false;
    review.start(request).unwrap();
    wait_finished(&review).await;
    let node_before = tree.main_line().nth(1).unwrap();
    let mut editor = EditedGame::from_tree(tree);
    review
        .snapshot()
        .report
        .unwrap()
        .apply(&mut editor)
        .unwrap();
    let comment = editor
        .tree()
        .node(node_before)
        .unwrap()
        .comments()
        .join(" ");
    assert!(comment.contains("hello"));
    assert!(comment.contains("[%eval"));
}

#[tokio::test]
async fn black_sacrifice_is_graded_brilliant() {
    let start = StartPosition::from_fen("4k3/8/3q4/8/4K3/8/8/8 b - - 0 1").unwrap();
    let mut tree = GameTree::new(start);
    add_uci_to_end(&mut tree, "d6d5");
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(-500, &["e4d5"])]));
    engine.push(Behavior::Reply(vec![
        line(-500, &["d6d5"]),
        line(0, &["e8e7"]),
    ]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves[0].quality, Some(MoveQuality::Brilliant));
}

#[test]
fn review_engine_validation_accepts_only_safe_binaries_and_options() {
    let engine = ReviewEngine {
        binary: EngineBinary::new("/fake/engine"),
        options: Vec::new(),
    };
    assert!(engine.is_valid());
    let mut invalid_path = engine.clone();
    invalid_path.binary = EngineBinary::new("");
    assert!(!invalid_path.is_valid());
    let mut bad_argument = engine.clone();
    bad_argument.binary.arguments = vec!["a\nb".into()];
    assert!(!bad_argument.is_valid());
    let mut bad_name = engine.clone();
    bad_name.options = vec![OptionValue::String {
        name: " ".into(),
        value: String::new(),
    }];
    assert!(!bad_name.is_valid());
    let mut bad_value = engine.clone();
    bad_value.options = vec![OptionValue::Combo {
        name: "Style".into(),
        value: "a\nb".into(),
    }];
    assert!(!bad_value.is_valid());
    let mut good_options = engine;
    good_options.options = vec![
        OptionValue::Check {
            name: "A".into(),
            value: true,
        },
        OptionValue::Button { name: "B".into() },
    ];
    assert!(good_options.is_valid());
}

#[tokio::test]
async fn invalid_remembered_engine_and_not_started_review_are_handled() {
    let store = MemoryStore::new();
    store.write(super::ENGINE_KEY, r#"{"bad":true}"#).unwrap();
    let loaded = ReviewSettings::load(&store);
    assert!(loaded.replaced.contains(&ReviewSettingName::Engine));
    assert!(loaded.settings.engine.is_none());
    let runtime = Handle::current();
    let mut review = GameReview::new(FakeEngine::new().launcher(), &runtime);
    assert_eq!(review.snapshot().status, ReviewStatus::Idle);
    assert!(review.snapshot().failure().is_none());
    assert!(!review.snapshot().can_continue());
    review.cancel();
    assert_eq!(review.snapshot().status, ReviewStatus::Idle);
    assert!(matches!(
        review.resume(),
        Err(ReviewError::NothingToContinue)
    ));
}

#[tokio::test]
async fn start_with_empty_engine_binary_or_invalid_tree_is_refused() {
    let runtime = Handle::current();
    let tree = parsed_tree("1. e4 *");
    let mut review = GameReview::new(FakeEngine::new().launcher(), &runtime);
    let mut request = review_request(&tree);
    request.engine.binary = EngineBinary::new("");
    assert_eq!(review.start(request).unwrap_err(), ReviewError::EmptyEngine);
    let mut request = review_request(&tree);
    request.engine.options = vec![OptionValue::Check {
        name: " ".into(),
        value: true,
    }];
    assert!(matches!(
        review.start(request),
        Err(ReviewError::InvalidOption { .. })
    ));
    let mut request = review_request(&tree);
    request.engine.binary.arguments = vec!["a\rb".into()];
    assert!(matches!(
        review.start(request),
        Err(ReviewError::InvalidOption { .. })
    ));
}

#[test]
fn shared_state_ignores_stale_events_and_cancels_when_the_job_vanishes() {
    let tree = parsed_tree("1. e4 *");
    let data = super::read_mainline::MainlineData::read(&tree).unwrap();
    let shared = super::store_state::SharedState::new();
    let (generation, _) = shared.begin(review_request(&tree), data);
    shared.apply_event(
        generation.wrapping_sub(1),
        super::run_searches::ReviewEvent::Finished,
    );
    assert_eq!(shared.snapshot().status, ReviewStatus::Running);
    shared.end_job(generation, None);
    assert_eq!(shared.snapshot().status, ReviewStatus::Cancelled);
}

#[test]
fn eval_comment_helper_keeps_comments_separate() {
    let empty =
        super::build_edits::update_eval_comments(&[String::new()], Score::Centipawns(5), false);
    assert_eq!(empty.len(), 2);
    assert!(empty[0].contains("[%eval"));
    let none = super::build_edits::update_eval_comments(&[], Score::Centipawns(5), false);
    assert_eq!(none.len(), 1);
    assert!(none[0].contains("[%eval"));
    let multiple = super::build_edits::update_eval_comments(
        &["hello".into(), "[%eval 1.00] x".into()],
        Score::Centipawns(5),
        true,
    );
    assert_eq!(multiple[0], "hello");
    assert!(multiple[1].contains("0.05"));
}

#[test]
fn edit_builder_without_analysis_skips_the_variation_target() {
    let tree = parsed_tree("1. e4 *");
    let data = super::read_mainline::MainlineData::read(&tree).unwrap();
    let mut request = review_request(&tree);
    request.options.compare_with_book = false;
    let node = tree.main_line().nth(1).unwrap();
    let moves = vec![super::build_report::MoveReport {
        node,
        side: shakmaty::Color::White,
        san: "e4".into(),
        is_null: false,
        score_before: None,
        score_after: None,
        best_move: None,
        quality: Some(MoveQuality::Blunder),
        accuracy: None,
        centipawn_loss: None,
        phase: kingfisher_domain::rate_moves::GamePhase::Opening,
    }];
    let analyses = std::collections::BTreeMap::new();
    let input = super::build_edits::EditInput {
        request: &request,
        data: &data,
        analyses: &analyses,
        moves: &moves,
    };
    let edits = super::build_edits::build_edits(&input);
    assert!(
        edits
            .iter()
            .any(|edit| matches!(edit, Edit::ToggleGlyph { glyph, .. } if *glyph == Glyph(4)))
    );
}

#[tokio::test]
async fn played_move_inside_the_search_uses_its_own_line_score() {
    let tree = parsed_tree("1. e4 e5 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(-100, &["g1f3"])]));
    engine.push(Behavior::Reply(vec![line(-100, &["g8f6"])]));
    engine.push(Behavior::Reply(vec![
        line(0, &["e2e4", "e7e5"]),
        line(-500, &["d2d4", "d7d5"]),
    ]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves[0].quality, None);
    assert_eq!(report.moves[0].score_after, Some(Score::Centipawns(0)));
    assert_eq!(report.moves[0].accuracy.unwrap().value(), 100.0);
    assert_eq!(report.moves[0].centipawn_loss.unwrap().value(), 0.0);
    assert_eq!(report.chart.points[0].score, Some(Score::Centipawns(0)));
    assert_eq!(report.rating.white_accuracy.unwrap().value(), 100.0);
    assert_eq!(report.rating.white_centipawn_loss.unwrap().value(), 0.0);
    assert_eq!(engine.requests().len(), 3);
    assert!(
        engine
            .requests()
            .iter()
            .all(|request| request.searchmoves.is_empty())
    );
}

#[tokio::test]
async fn good_move_outside_search_without_loss_needs_no_second_search() {
    let tree = parsed_tree("1. e4 *");
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(0, &["g8f6"])]));
    engine.push(Behavior::Reply(vec![
        line(0, &["d2d4"]),
        line(0, &["g1f3"]),
    ]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves[0].score_after, Some(Score::Centipawns(0)));
    assert_eq!(report.moves[0].quality, None);
    assert_eq!(report.moves[0].centipawn_loss.unwrap().value(), 0.0);
    assert_eq!(engine.requests().len(), 2);
}

#[tokio::test]
async fn stalemate_from_a_won_position_is_a_blunder_with_known_value() {
    let start = StartPosition::from_fen("7k/8/6K1/8/8/8/8/5Q2 w - - 0 1").unwrap();
    let mut tree = GameTree::new(start);
    add_uci_to_end(&mut tree, "f1f7");
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(600, &["f1f2"])]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves.len(), 1);
    assert_eq!(report.moves[0].quality, Some(MoveQuality::Blunder));
    assert_eq!(report.moves[0].score_after, Some(Score::Centipawns(0)));
    assert_eq!(report.chart.points[0].score, Some(Score::Centipawns(0)));
    assert!(report.moves[0].accuracy.is_some());
    assert!(report.rating.white_accuracy.is_some());
}

#[tokio::test]
async fn comments_stay_separate_when_an_evaluation_is_added() {
    let tree = parsed_tree("1. e4 {gut} {zweiter} e5 *");
    let node_id = tree.main_line().nth(1).unwrap();
    assert_eq!(tree.node(node_id).unwrap().comments().len(), 2);
    let engine = blunder_engine();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    let mut request = review_request(&tree);
    request.options.compare_with_book = false;
    request.options.add_better_variation = false;
    review.start(request).unwrap();
    wait_finished(&review).await;
    let mut editor = EditedGame::from_tree(tree);
    review
        .snapshot()
        .report
        .unwrap()
        .apply(&mut editor)
        .unwrap();
    let comments = editor.tree().node(node_id).unwrap().comments();
    assert!(comments.iter().any(|comment| comment == "gut"));
    assert!(comments.iter().any(|comment| comment == "zweiter"));
    assert!(
        comments
            .iter()
            .any(|comment| read_comment(comment).eval.is_some())
    );
    assert!(
        !comments
            .iter()
            .any(|comment| comment.contains("gut zweiter"))
    );
}

#[tokio::test]
async fn opening_exit_is_reported_after_the_last_named_position() {
    let pgn = "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O 9. h3 Nb8 10. d4 Nbd7 11. a3 a5 *";
    let tree = parsed_tree(pgn);
    let positions: Vec<Chess> = tree
        .main_line()
        .map(|id| tree.node(id).unwrap().position().clone())
        .collect();
    let last_named = positions
        .iter()
        .rposition(|position| find_opening(position).is_some())
        .unwrap();
    let engine = FakeEngine::new();
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    let expected = (last_named + 1 < positions.len()).then(|| super::OpeningExit {
        ply: last_named,
        move_number: u32::try_from(last_named / 2 + 1).unwrap(),
    });
    assert_eq!(report.opening_left, expected);
    let mut editor = EditedGame::from_tree(tree);
    report.apply(&mut editor).unwrap();
    let has_novelty = editor
        .tree()
        .descendants(editor.tree().root())
        .unwrap()
        .any(|id| {
            editor
                .tree()
                .node(id)
                .unwrap()
                .glyphs()
                .contains(&Glyph(146))
        });
    assert!(!has_novelty);
}

fn e4_move() -> Move {
    let position = Chess::default();
    UciMove::from_ascii(b"e2e4")
        .unwrap()
        .to_move(&position)
        .unwrap()
}

fn outside_line_engine(restricted: Behavior) -> FakeEngine {
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(-300, &["g8f6"])]));
    engine.push(Behavior::Reply(vec![
        line(100, &["d2d4"]),
        line(50, &["g1f3"]),
    ]));
    engine.push_restricted(restricted);
    engine
}

async fn wait_request_count(engine: &FakeEngine, count: usize) {
    for _ in 0..2000 {
        if engine.requests().len() >= count {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("engine did not receive {count} requests");
}

#[tokio::test]
async fn outside_search_move_is_verified_with_searchmoves() {
    let tree = parsed_tree("1. e4 *");
    let engine = outside_line_engine(Behavior::Reply(vec![line(80, &["e2e4"])]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let snapshot = review.snapshot();
    assert_eq!(snapshot.progress.completed, 2);
    assert_eq!(snapshot.progress.total, 2);
    let report = snapshot.report.unwrap();
    assert_eq!(report.moves[0].score_before, Some(Score::Centipawns(100)));
    assert_eq!(report.moves[0].score_after, Some(Score::Centipawns(80)));
    assert_eq!(report.moves[0].quality, None);
    assert_eq!(report.moves[0].centipawn_loss.unwrap().value(), 20.0);
    assert!(report.moves[0].accuracy.unwrap().value() > 90.0);
    let requests = engine.requests();
    assert_eq!(requests.len(), 3);
    let restricted = &requests[2];
    assert_eq!(restricted.searchmoves, vec![e4_move()]);
    assert_eq!(restricted.position, Chess::default());
    assert!(restricted.moves.is_empty());
    assert_eq!(restricted.limit, SearchLimit::Depth(2));
    assert_eq!(restricted.multipv, MultiPv::new(2).unwrap());
}

#[tokio::test]
async fn engine_ignoring_searchmoves_falls_back_to_after_search_comparison() {
    let tree = parsed_tree("1. e4 *");
    let engine = outside_line_engine(Behavior::Reply(vec![line(500, &["d2d4"])]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves[0].score_after, Some(Score::Centipawns(-300)));
    assert_eq!(report.moves[0].quality, Some(MoveQuality::Blunder));
    assert_eq!(report.moves[0].centipawn_loss.unwrap().value(), 400.0);
    assert!(report.moves[0].accuracy.unwrap().value() < 50.0);
    assert_eq!(engine.requests().len(), 3);
}

#[tokio::test]
async fn cancel_during_second_search_resumes_and_verifies_the_move() {
    let tree = parsed_tree("1. e4 *");
    let engine = outside_line_engine(Behavior::Hang);
    engine.push_restricted(Behavior::Reply(vec![line(80, &["e2e4"])]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    review.start(review_request(&tree)).unwrap();
    wait_request_count(&engine, 3).await;
    assert_eq!(review.snapshot().progress.completed, 1);
    review.cancel();
    assert_eq!(review.snapshot().status, ReviewStatus::Cancelled);
    wait_live_zero(&engine).await;
    assert!(review.snapshot().can_continue());
    review.resume().unwrap();
    wait_finished(&review).await;
    let snapshot = review.snapshot();
    assert_eq!(snapshot.progress.completed, 2);
    let report = snapshot.report.unwrap();
    assert_eq!(report.moves[0].score_after, Some(Score::Centipawns(80)));
    assert_eq!(report.moves[0].quality, None);
    let requests = engine.requests();
    assert_eq!(requests.len(), 5);
    assert_eq!(requests[4].searchmoves, vec![e4_move()]);
}
#[tokio::test]
async fn dubious_quality_is_marked_and_skips_variation_when_only_mistakes() {
    let tree = parsed_tree("1. e4 e5 *");
    let run = |only_mistakes: bool| {
        let engine = FakeEngine::new();
        engine.push(Behavior::Reply(vec![line(-80, &["g1f3"])]));
        engine.push(Behavior::Reply(vec![line(-80, &["g8f6"])]));
        engine.push(Behavior::Reply(vec![
            line(0, &["d2d4", "d7d5"]),
            line(-80, &["c2c4", "e7e5"]),
        ]));
        (engine, only_mistakes)
    };
    for (engine, only_mistakes) in [run(false), run(true)] {
        let mut review = GameReview::new(engine.launcher(), &Handle::current());
        let mut request = review_request(&tree);
        request.options.compare_with_book = false;
        request.options.only_mark_mistakes = only_mistakes;
        review.start(request).unwrap();
        wait_finished(&review).await;
        let report = review.snapshot().report.unwrap();
        assert_eq!(report.moves[0].quality, Some(MoveQuality::Dubious));
        let mut editor = EditedGame::from_tree(tree.clone());
        report.apply(&mut editor).unwrap();
        let root = editor.tree().root();
        let e4 = editor.tree().children(root).unwrap()[0];
        let node = editor.tree().node(e4).unwrap();
        assert_eq!(node.glyphs().contains(&Glyph(6)), !only_mistakes);
        assert_eq!(
            report
                .edits
                .iter()
                .any(|edit| matches!(edit, Edit::Attach { .. })),
            !only_mistakes
        );
    }
}

#[tokio::test]
async fn overwriting_preserves_non_quality_glyphs_and_removes_stale_marks() {
    let tree = parsed_tree("1. e4! $146 *");
    let node_id = tree.main_line().nth(1).unwrap();
    assert!(tree.node(node_id).unwrap().glyphs().contains(&Glyph(146)));
    let engine = FakeEngine::new();
    engine.push(Behavior::Reply(vec![line(0, &["g8f6"])]));
    engine.push(Behavior::Reply(vec![
        line(0, &["e2e4"]),
        line(0, &["d2d4"]),
    ]));
    let mut review = GameReview::new(engine.launcher(), &Handle::current());
    let mut request = review_request(&tree);
    request.options.compare_with_book = false;
    request.options.add_better_variation = false;
    request.options.overwrite_earlier_marks = true;
    review.start(request).unwrap();
    wait_finished(&review).await;
    let report = review.snapshot().report.unwrap();
    assert_eq!(report.moves[0].quality, None);
    let mut editor = EditedGame::from_tree(tree);
    report.apply(&mut editor).unwrap();
    let glyphs = editor.tree().node(node_id).unwrap().glyphs();
    assert!(glyphs.contains(&Glyph(146)));
    assert!(!glyphs.contains(&Glyph(1)));
}
