#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests create paused Tokio runtimes to drive the async analysis driver"
)]

use crate::run_engine::EngineId;
use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move, Position, Role, Square};
use tokio::runtime::Handle;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use kingfisher_domain::position_score::{Score, Wdl};

use crate::run_engine::{
    BestMove, EngineBinary, EngineDescription, EngineError, EngineLauncher, EngineLog,
    EngineLogDirection, EngineOption, EngineSession, LineSink, MultiPv, OptionRejection,
    OptionValue, ScoreBound, SearchEnd, SearchLimit, SearchLine, SearchRequest, write_engine_log,
};
use crate::run_jobs::Cancel;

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

fn decision_with(ids: &[&str]) -> Decision {
    Decision::new(
        path_at(start_position()),
        ids.iter().map(|name| config(name)).collect(),
    )
}

fn uci_move(position: &Chess, token: &str) -> Move {
    UciMove::from_ascii(token.as_bytes())
        .unwrap()
        .to_move(position)
        .unwrap()
}

fn square(name: &str) -> Square {
    Square::from_ascii(name.as_bytes()).unwrap()
}

fn manual_move(from: &str, to: &str) -> Move {
    Move::Normal {
        role: Role::Knight,
        from: square(from),
        capture: None,
        to: square(to),
        promotion: None,
    }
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

fn other_line(rank: u16, depth: u32, cp: i32) -> SearchLine {
    line_in(&other_position(), (rank, depth, cp), &["a1a2"])
}

fn command(decision: &mut Decision, at: u64, command: Command) -> super::judge_searches::Outcome {
    decision.apply(Duration::from_millis(at), Event::Command(command))
}

fn lines_event(name: &str, token: SearchToken, lines: Vec<SearchLine>) -> Event {
    Event::Lines(LineReport {
        engine: id(name),
        token,
        lines,
    })
}

fn effect_closes(out: &super::judge_searches::Outcome, name: &str) -> bool {
    out.effects
        .iter()
        .any(|effect| matches!(effect, Effect::CloseActor { engine } if *engine == id(name)))
}

fn start_effect(effect: &Effect) -> &super::send_commands::StartSearchEffect {
    match effect {
        Effect::StartSearch(start) => start,
        _ => panic!("expected a start effect"),
    }
}

fn only_start(out: &super::judge_searches::Outcome) -> &super::send_commands::StartSearchEffect {
    let starts: Vec<_> = out
        .effects
        .iter()
        .filter(|effect| matches!(effect, Effect::StartSearch(_)))
        .collect();
    assert_eq!(starts.len(), 1);
    start_effect(starts[0])
}

fn started_token(out: &super::judge_searches::Outcome) -> SearchToken {
    only_start(out).token
}

fn active_engine_with_settings(name: &str, settings: SearchSettings) -> (Decision, SearchToken) {
    let config = EngineConfig::new(id(name), EngineBinary::new(engine_path(name)), settings);
    let mut decision = Decision::new(path_at(start_position()), vec![config]);
    command(
        &mut decision,
        0,
        Command::SetEnabled {
            engine: id(name),
            enabled: true,
        },
    );
    let tick = decision.apply(Duration::from_millis(100), Event::Tick);
    let token = started_token(&tick);
    decision.apply(
        Duration::from_millis(100),
        Event::SearchStarted(EngineSearch {
            engine: id(name),
            token,
        }),
    );
    (decision, token)
}

fn active_engine_decision(name: &str) -> (Decision, SearchToken) {
    let mut decision = decision_with(&[name]);
    let changed = command(
        &mut decision,
        0,
        Command::SetEnabled {
            engine: id(name),
            enabled: true,
        },
    );
    assert!(changed.changed);
    let tick = decision.apply(Duration::from_millis(100), Event::Tick);
    let token = started_token(&tick);
    decision.apply(
        Duration::from_millis(100),
        Event::SearchStarted(EngineSearch {
            engine: id(name),
            token,
        }),
    );
    (decision, token)
}

fn snapshot_engine<'a>(snapshot: &'a AnalysisSnapshot, name: &str) -> &'a super::EngineAnalysis {
    snapshot.engine(&id(name)).unwrap()
}

fn status(decision: &Decision, name: &str) -> EngineStatus {
    snapshot_engine(&decision.snapshot(), name).status.clone()
}

// --- pure state machine tests ---------------------------------------------

#[test]
fn engines_start_off_with_no_lines_and_permission() {
    let decision = decision_with(&["a"]);
    let initial = decision.snapshot();
    assert_eq!(initial.position, start_position());
    assert!(initial.allowed);
    let engine = snapshot_engine(&initial, "a");
    assert!(!engine.enabled);
    assert_eq!(engine.status, EngineStatus::Off);
    assert_eq!(
        engine.lines,
        ShownLines::Empty {
            position: start_position()
        }
    );
}

#[test]
fn enabling_an_engine_while_permission_is_revoked_still_changes_state() {
    let mut decision = decision_with(&["a"]);
    command(&mut decision, 0, Command::SetPermission(false));
    let enabled = command(
        &mut decision,
        10,
        Command::SetEnabled {
            engine: id("a"),
            enabled: true,
        },
    );
    assert!(enabled.changed);
    let snapshot = decision.snapshot();
    let engine = snapshot_engine(&snapshot, "a");
    assert!(engine.enabled);
    assert_eq!(engine.status, EngineStatus::Off);
    let disabled = command(
        &mut decision,
        20,
        Command::SetEnabled {
            engine: id("a"),
            enabled: false,
        },
    );
    assert!(disabled.changed);
    assert!(!snapshot_engine(&decision.snapshot(), "a").enabled);
}

#[test]
fn granting_permission_with_a_disabled_engine_still_notifies() {
    let mut decision = decision_with(&["a"]);
    command(&mut decision, 0, Command::SetPermission(false));
    let granted = command(&mut decision, 10, Command::SetPermission(true));
    assert!(granted.changed);
    assert!(decision.snapshot().allowed);
}

#[test]
fn every_started_search_gets_a_new_token() {
    let mut decision = Decision::new(path_at(start_position()), Vec::new());
    let first = decision.next_token();
    let second = decision.next_token();
    assert_ne!(first, second);
    assert_eq!(first.0 + 1, second.0);
}

#[test]
fn navigating_with_disabled_engines_still_changes_the_snapshot() {
    let mut decision = decision_with(&["a"]);
    let out = command(
        &mut decision,
        0,
        Command::Navigate(Box::new(path_at(other_position()))),
    );
    assert!(out.changed);
    assert_eq!(decision.snapshot().position, other_position());
}

#[test]
fn enabling_an_engine_waits_for_the_debounce() {
    let mut decision = decision_with(&["a"]);
    let out = command(
        &mut decision,
        0,
        Command::SetEnabled {
            engine: id("a"),
            enabled: true,
        },
    );
    assert!(out.changed);
    assert!(effect_closes(&out, "a"));
    let snapshot = decision.snapshot();
    let engine = snapshot_engine(&snapshot, "a");
    assert!(engine.enabled);
    assert_eq!(engine.status, EngineStatus::Starting);
    assert_eq!(
        engine.lines,
        ShownLines::Waiting {
            position: start_position()
        }
    );
    assert_eq!(decision.next_deadline(), Some(NAVIGATION_DELAY));
    let early = decision.apply(Duration::from_millis(50), Event::Tick);
    assert!(!early.changed);
    assert!(early.effects.is_empty());
}

#[test]
fn the_debounced_search_starts_with_the_shown_position_and_reports_running() {
    let mut decision = decision_with(&["a"]);
    command(
        &mut decision,
        0,
        Command::SetEnabled {
            engine: id("a"),
            enabled: true,
        },
    );
    let due = decision.apply(NAVIGATION_DELAY, Event::Tick);
    let start = only_start(&due);
    assert_eq!(start.engine, id("a"));
    assert_eq!(start.request.position, start_position());
    assert_eq!(start.request.multipv.get(), 1);
    assert_eq!(
        start.request.limit,
        crate::run_engine::SearchLimit::Infinite
    );
    assert_eq!(start.options, Vec::<OptionValue>::new());
    assert_eq!(decision.next_deadline(), None);
    let update = EngineSearch {
        engine: id("a"),
        token: start.token,
    };
    let started = decision.apply(NAVIGATION_DELAY, Event::SearchStarted(update.clone()));
    assert!(started.changed);
    assert_eq!(
        snapshot_engine(&decision.snapshot(), "a").status,
        EngineStatus::Running
    );
    let repeat = decision.apply(NAVIGATION_DELAY, Event::SearchStarted(update));
    assert!(!repeat.changed);
}

#[test]
fn switching_the_same_engine_on_twice_is_idempotent() {
    let mut decision = decision_with(&["a"]);
    let on = enable_command(&mut decision, 0, "a", true);
    assert!(on.changed);
    let again = enable_command(&mut decision, 10, "a", true);
    assert!(!again.changed);
    assert!(again.effects.is_empty());
}

#[test]
fn switching_the_same_engine_off_twice_is_idempotent() {
    let mut decision = decision_with(&["a"]);
    enable_command(&mut decision, 0, "a", true);
    let off = enable_command(&mut decision, 20, "a", false);
    assert!(off.changed);
    assert!(
        off.effects
            .iter()
            .any(|effect| matches!(effect, Effect::CloseActor { .. }))
    );
    let off_again = enable_command(&mut decision, 30, "a", false);
    assert!(!off_again.changed);
    assert!(off_again.effects.is_empty());
    let unknown = command(
        &mut decision,
        40,
        Command::Toggle {
            engine: id("missing"),
        },
    );
    assert!(!unknown.changed);
}

fn enable_command(
    decision: &mut Decision,
    at: u64,
    name: &str,
    enabled: bool,
) -> super::judge_searches::Outcome {
    command(
        decision,
        at,
        Command::SetEnabled {
            engine: id(name),
            enabled,
        },
    )
}

#[test]
fn illegal_stale_or_out_of_range_lines_never_reach_state() {
    let (mut decision, token) = active_engine_decision("a");
    let at = Duration::from_millis(100);
    let bad_tail = search_line(
        1,
        9,
        10,
        vec![
            uci_move(&start_position(), "e2e4"),
            uci_move(&start_position(), "e2e4"),
        ],
    );
    let rejected = vec![
        lines_event("a", token, vec![other_line(1, 5, 30)]),
        lines_event("a", token, vec![bad_tail]),
        lines_event("a", SearchToken(token.0 + 1), vec![start_line(1, 12, 10)]),
        lines_event("missing", token, vec![start_line(1, 12, 10)]),
        lines_event("a", token, vec![start_line(2, 9, 10)]),
    ];
    for event in rejected {
        assert!(!decision.apply(at, event).changed);
    }
    assert_eq!(
        snapshot_engine(&decision.snapshot(), "a").lines,
        ShownLines::Waiting {
            position: start_position()
        }
    );
}

#[test]
fn lines_merge_by_rank_and_only_deeper_or_equal_lines_replace() {
    let settings = SearchSettings {
        lines: MultiPv::new(3).unwrap(),
        ..SearchSettings::default()
    };
    let (mut decision, token) = active_engine_with_settings("a", settings);
    let accepted = decision.apply(
        Duration::from_millis(100),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![
                start_line(1, 5, 30),
                start_line(2, 4, 20),
                start_line(3, 9, 10),
            ],
        }),
    );
    assert!(accepted.changed);
    let lines = snapshot_engine(&decision.snapshot(), "a")
        .lines
        .lines()
        .to_vec();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].depth, 5);
    assert_eq!(lines[1].depth, 4);
    assert_eq!(lines[2].depth, 9);
    let shallower = decision.apply(
        Duration::from_millis(120),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 3, 10), start_line(2, 4, 20)],
        }),
    );
    assert!(!shallower.changed);
    let deeper = decision.apply(
        Duration::from_millis(250),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 8, 40)],
        }),
    );
    assert!(deeper.changed);
    let lines = snapshot_engine(&decision.snapshot(), "a")
        .lines
        .lines()
        .to_vec();
    assert_eq!(lines[0].depth, 8);
    assert_eq!(lines[0].score, Score::Centipawns(40));
}

#[test]
fn line_updates_are_throttled_and_the_newest_update_wins() {
    let (mut decision, token) = active_engine_decision("a");
    let first = decision.apply(
        Duration::from_millis(100),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 100, 10)],
        }),
    );
    assert!(first.changed);
    assert_eq!(line_depth(&decision, "a"), 100);
    let pending = decision.apply(
        Duration::from_millis(110),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 101, 20)],
        }),
    );
    assert!(!pending.changed);
    assert_eq!(line_depth(&decision, "a"), 100);
    let newer = decision.apply(
        Duration::from_millis(130),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 102, 30)],
        }),
    );
    assert!(!newer.changed);
    let early = decision.apply(Duration::from_millis(199), Event::Tick);
    assert!(!early.changed);
    let due = decision.apply(Duration::from_millis(200), Event::Tick);
    assert!(due.changed);
    assert_eq!(line_depth(&decision, "a"), 102);
    assert!(UPDATE_INTERVAL.as_millis() >= 100);
}

#[test]
fn a_line_after_a_due_throttle_window_commits_immediately() {
    let (mut decision, token) = active_engine_decision("a");
    decision.apply(
        Duration::from_millis(100),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 10, 0)],
        }),
    );
    let pending = decision.apply(
        Duration::from_millis(150),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 11, 0)],
        }),
    );
    assert!(!pending.changed);
    let inline = decision.apply(
        Duration::from_millis(220),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 12, 0)],
        }),
    );
    assert!(inline.changed);
    assert_eq!(line_depth(&decision, "a"), 12);
    let next_pending = decision.apply(
        Duration::from_millis(230),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 13, 0)],
        }),
    );
    assert!(!next_pending.changed);
    let due = decision.apply(Duration::from_millis(320), Event::Tick);
    assert!(due.changed);
    assert_eq!(line_depth(&decision, "a"), 13);
}

fn line_depth(decision: &Decision, name: &str) -> u32 {
    snapshot_engine(&decision.snapshot(), name).lines.lines()[0].depth
}

#[test]
fn a_line_exactly_one_interval_after_the_last_flush_commits_immediately() {
    let (mut decision, token) = active_engine_decision("a");
    decision.apply(
        Duration::from_millis(100),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 1, 0)],
        }),
    );
    let second = decision.apply(
        Duration::from_millis(200),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 2, 0)],
        }),
    );
    assert!(second.changed);
    assert_eq!(line_depth(&decision, "a"), 2);
    let out = decision.apply(
        Duration::from_millis(300),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 3, 0)],
        }),
    );
    assert!(out.changed);
    assert_eq!(line_depth(&decision, "a"), 3);
}

#[test]
fn equal_depth_replaces_a_line_but_an_identical_line_is_not_a_change() {
    let (mut decision, token) = active_engine_decision("a");
    let first = decision.apply(
        Duration::from_millis(100),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 5, 10)],
        }),
    );
    assert!(first.changed);
    let same = decision.apply(
        Duration::from_millis(200),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 5, 10)],
        }),
    );
    assert!(!same.changed);
    let changed_score = decision.apply(
        Duration::from_millis(300),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 5, 99)],
        }),
    );
    assert!(changed_score.changed);
    let shown = snapshot_engine(&decision.snapshot(), "a")
        .lines
        .lines()
        .to_vec();
    assert_eq!(shown[0].score, Score::Centipawns(99));
}

#[test]
fn navigation_cancels_the_old_search_and_clears_old_lines() {
    let (mut decision, old_token) = active_engine_decision("a");
    let first = command(
        &mut decision,
        100,
        Command::Navigate(Box::new(path_at(other_position()))),
    );
    assert!(first.changed);
    assert!(first.effects.iter().any(|effect| {
        matches!(effect, Effect::CancelSearch { engine, token } if *engine == id("a") && *token == old_token)
    }));
    let snapshot = decision.snapshot();
    assert_eq!(snapshot.position, other_position());
    assert_eq!(
        snapshot_engine(&snapshot, "a").lines,
        ShownLines::Waiting {
            position: other_position()
        }
    );
    let stale = decision.apply(
        Duration::from_millis(120),
        Event::Lines(LineReport {
            engine: id("a"),
            token: old_token,
            lines: vec![start_line(1, 8, 10)],
        }),
    );
    assert!(!stale.changed);
}

#[test]
fn rapid_navigation_only_starts_the_last_position() {
    let (mut decision, _) = active_engine_decision("a");
    command(
        &mut decision,
        100,
        Command::Navigate(Box::new(path_at(other_position()))),
    );
    command(
        &mut decision,
        150,
        Command::Navigate(Box::new(path_at(third_position()))),
    );
    assert_eq!(decision.next_deadline(), Some(Duration::from_millis(250)));
    let early = decision.apply(Duration::from_millis(240), Event::Tick);
    assert!(
        early
            .effects
            .iter()
            .all(|effect| !matches!(effect, Effect::StartSearch(_)))
    );
    let due = decision.apply(Duration::from_millis(250), Event::Tick);
    let start = only_start(&due);
    assert_eq!(start.request.position, third_position());
    assert_eq!(decision.snapshot().position, third_position());
    let same = command(
        &mut decision,
        260,
        Command::Navigate(Box::new(path_at(third_position()))),
    );
    assert!(!same.changed);
    assert!(same.effects.is_empty());
}

#[test]
fn mate_and_stalemate_positions_have_explicit_no_moves_state() {
    let mut decision = decision_with(&["a"]);
    command(
        &mut decision,
        0,
        Command::SetEnabled {
            engine: id("a"),
            enabled: true,
        },
    );
    let mate = command(
        &mut decision,
        10,
        Command::Navigate(Box::new(path_at(mate_position()))),
    );
    assert!(mate.changed);
    let snapshot = decision.snapshot();
    let engine = snapshot_engine(&snapshot, "a");
    assert!(engine.enabled);
    assert_eq!(engine.status, EngineStatus::Finished);
    assert_eq!(
        engine.lines,
        ShownLines::NoLegalMoves {
            position: mate_position()
        }
    );
    assert!(engine.lines.lines().is_empty());
    assert_eq!(decision.next_deadline(), None);
    let tick = decision.apply(Duration::from_secs(5), Event::Tick);
    assert!(tick.effects.is_empty());
    let stale = command(
        &mut decision,
        20,
        Command::Navigate(Box::new(path_at(stalemate_position()))),
    );
    assert!(stale.changed);
    assert_eq!(
        snapshot_engine(&decision.snapshot(), "a").lines,
        ShownLines::NoLegalMoves {
            position: stalemate_position()
        }
    );
}

#[test]
fn navigating_away_from_a_terminal_position_schedules_a_search_again() {
    let mut decision = decision_with(&["a"]);
    command(
        &mut decision,
        0,
        Command::SetEnabled {
            engine: id("a"),
            enabled: true,
        },
    );
    command(
        &mut decision,
        10,
        Command::Navigate(Box::new(path_at(mate_position()))),
    );
    let back = command(
        &mut decision,
        30,
        Command::Navigate(Box::new(path_at(start_position()))),
    );
    assert!(back.changed);
    assert_eq!(
        snapshot_engine(&decision.snapshot(), "a").lines,
        ShownLines::Waiting {
            position: start_position()
        }
    );
    assert_eq!(decision.next_deadline(), Some(Duration::from_millis(130)));
}

#[test]
fn partial_cache_is_shown_and_continued_without_shallower_lines() {
    let (mut decision, token) = active_engine_decision("a");
    decision.apply(
        Duration::from_millis(100),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 8, 30)],
        }),
    );
    command(
        &mut decision,
        110,
        Command::Navigate(Box::new(path_at(other_position()))),
    );
    command(
        &mut decision,
        120,
        Command::Navigate(Box::new(path_at(start_position()))),
    );
    assert_eq!(status(&decision, "a"), EngineStatus::Starting);
    assert_eq!(line_depth(&decision, "a"), 8);
    let key = CacheKey {
        position: start_position(),
        history: Vec::new(),
        engine: id("a"),
        settings: SearchSettings::default(),
    };
    assert!(!decision.cache.get(&key).unwrap().finished);
    let due = decision.apply(Duration::from_millis(220), Event::Tick);
    let start = only_start(&due);
    let shallow = decision.apply(
        Duration::from_millis(230),
        Event::Lines(LineReport {
            engine: id("a"),
            token: start.token,
            lines: vec![start_line(1, 4, 10)],
        }),
    );
    assert!(!shallow.changed);
    let deeper = decision.apply(
        Duration::from_millis(340),
        Event::Lines(LineReport {
            engine: id("a"),
            token: start.token,
            lines: vec![start_line(1, 9, 40)],
        }),
    );
    assert!(deeper.changed);
    assert_eq!(line_depth(&decision, "a"), 9);
}

#[test]
fn finished_cache_is_shown_at_once_and_does_not_search_again() {
    let (mut decision, token) = active_engine_decision("a");
    decision.apply(
        Duration::from_millis(100),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 9, 40)],
        }),
    );
    let ended = decision.apply(
        Duration::from_millis(110),
        Event::SearchEnded(EngineSearch {
            engine: id("a"),
            token,
        }),
    );
    assert!(ended.changed);
    let key = CacheKey {
        position: start_position(),
        history: Vec::new(),
        engine: id("a"),
        settings: SearchSettings::default(),
    };
    assert!(decision.cache.get(&key).unwrap().finished);
    command(
        &mut decision,
        120,
        Command::Navigate(Box::new(path_at(other_position()))),
    );
    let returned = command(
        &mut decision,
        130,
        Command::Navigate(Box::new(path_at(start_position()))),
    );
    assert!(returned.changed);
    let snapshot = decision.snapshot();
    let engine = snapshot_engine(&snapshot, "a");
    assert_eq!(engine.status, EngineStatus::Finished);
    assert_eq!(engine.lines.lines()[0].depth, 9);
    assert_eq!(decision.next_deadline(), None);
}

#[test]
fn search_end_marks_the_cache_finished_and_finished_cache_skips_searching() {
    let (mut decision, token) = active_engine_decision("a");
    let ended = decision.apply(
        Duration::from_millis(200),
        Event::SearchEnded(EngineSearch {
            engine: id("a"),
            token,
        }),
    );
    assert!(ended.changed);
    assert_eq!(
        snapshot_engine(&decision.snapshot(), "a").status,
        EngineStatus::Finished
    );
    assert!(
        !ended
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::CancelSearch { .. }))
    );
    let left = command(
        &mut decision,
        210,
        Command::Navigate(Box::new(path_at(other_position()))),
    );
    assert!(left.changed);
    let returned = command(
        &mut decision,
        220,
        Command::Navigate(Box::new(path_at(start_position()))),
    );
    assert!(returned.changed);
    let engine = decision.snapshot();
    let engine = snapshot_engine(&engine, "a");
    assert_eq!(engine.status, EngineStatus::Finished);
    assert_eq!(
        engine.lines,
        ShownLines::Empty {
            position: start_position()
        }
    );
    assert_eq!(decision.next_deadline(), None);
    let tick = decision.apply(Duration::from_secs(2), Event::Tick);
    assert!(
        !tick
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::StartSearch(_)))
    );
}

#[test]
fn stale_search_end_is_ignored() {
    let (mut decision, token) = active_engine_decision("a");
    let stale = decision.apply(
        Duration::from_millis(200),
        Event::SearchEnded(EngineSearch {
            engine: id("a"),
            token: SearchToken(token.0 + 1),
        }),
    );
    assert!(!stale.changed);
    assert!(stale.effects.is_empty());
    let unknown = decision.apply(
        Duration::from_millis(200),
        Event::SearchEnded(EngineSearch {
            engine: id("missing"),
            token,
        }),
    );
    assert!(!unknown.changed);
}

#[test]
fn failure_sets_terminal_status_and_later_failures_are_ignored() {
    let (mut decision, _token) = active_engine_decision("a");
    let failed = decision.apply(
        Duration::from_millis(200),
        Event::SearchFailed {
            engine: id("a"),
            error: EngineError::Silent,
        },
    );
    assert!(failed.changed);
    assert!(
        failed
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::CloseActor { .. }))
    );
    let snapshot = decision.snapshot();
    let engine = snapshot_engine(&snapshot, "a");
    assert!(engine.enabled);
    assert_eq!(engine.status, EngineStatus::Failed(EngineError::Silent));
    assert_eq!(
        engine.lines,
        ShownLines::Empty {
            position: start_position()
        }
    );
    let again = decision.apply(
        Duration::from_millis(210),
        Event::SearchFailed {
            engine: id("a"),
            error: EngineError::Crashed {
                stderr: Vec::new(),
                stdout: Vec::new(),
            },
        },
    );
    assert!(!again.changed);
}

#[test]
fn a_failed_engine_stays_failed_across_navigation_and_settings_until_retried() {
    let (mut decision, _token) = active_engine_decision("a");
    decision.apply(
        Duration::from_millis(200),
        Event::SearchFailed {
            engine: id("a"),
            error: EngineError::Silent,
        },
    );
    command(
        &mut decision,
        220,
        Command::Navigate(Box::new(path_at(other_position()))),
    );
    assert_eq!(
        status(&decision, "a"),
        EngineStatus::Failed(EngineError::Silent)
    );
    command(
        &mut decision,
        230,
        Command::SetSettings {
            engine: id("a"),
            settings: SearchSettings {
                lines: MultiPv::new(2).unwrap(),
                limit: SearchLimit::Depth(10),
                options: Vec::new(),
            },
        },
    );
    assert_eq!(
        status(&decision, "a"),
        EngineStatus::Failed(EngineError::Silent)
    );
    let retry = command(
        &mut decision,
        240,
        Command::SetEnabled {
            engine: id("a"),
            enabled: true,
        },
    );
    assert!(retry.changed);
    assert_eq!(status(&decision, "a"), EngineStatus::Starting);
    let due = decision.apply(Duration::from_millis(340), Event::Tick);
    let start = only_start(&due);
    assert_eq!(start.request.position, other_position());
    assert_eq!(start.request.multipv.get(), 2);
    assert_eq!(start.request.limit, SearchLimit::Depth(10));
}

#[test]
fn stale_line_after_failure_is_ignored_and_failure_while_off_is_ignored() {
    let (mut decision, token) = active_engine_decision("a");
    decision.apply(
        Duration::from_millis(200),
        Event::SearchFailed {
            engine: id("a"),
            error: EngineError::NotAnEngine,
        },
    );
    let late_lines = decision.apply(
        Duration::from_millis(210),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 5, 10)],
        }),
    );
    assert!(!late_lines.changed);
    command(
        &mut decision,
        220,
        Command::SetEnabled {
            engine: id("a"),
            enabled: false,
        },
    );
    let quiet = decision.apply(
        Duration::from_millis(230),
        Event::SearchFailed {
            engine: id("a"),
            error: EngineError::Silent,
        },
    );
    assert!(!quiet.changed);
    assert_eq!(
        snapshot_engine(&decision.snapshot(), "a").status,
        EngineStatus::Off
    );
}

#[test]
fn settings_change_cancels_and_restarts_with_new_values() {
    let (mut decision, old_token) = active_engine_decision("a");
    let settings = hashed_settings(2, 64);
    let same = command(
        &mut decision,
        100,
        Command::SetSettings {
            engine: id("a"),
            settings: SearchSettings::default(),
        },
    );
    assert!(!same.changed);
    let changed = command(
        &mut decision,
        110,
        Command::SetSettings {
            engine: id("a"),
            settings: settings.clone(),
        },
    );
    assert!(changed.changed);
    assert!(changed.effects.iter().any(|effect| {
        matches!(effect, Effect::CancelSearch { token, .. } if *token == old_token)
    }));
    assert_eq!(
        snapshot_engine(&decision.snapshot(), "a").settings,
        settings
    );
    let due = decision.apply(Duration::from_millis(210), Event::Tick);
    let start = only_start(&due);
    assert_eq!(start.request.multipv.get(), 2);
    assert_eq!(
        start.request.limit,
        crate::run_engine::SearchLimit::Depth(12)
    );
    assert_eq!(
        start.options,
        vec![
            OptionValue::Spin {
                name: "Threads".into(),
                value: 2
            },
            OptionValue::Spin {
                name: "Hash".into(),
                value: 64
            }
        ]
    );
}

#[test]
fn rejected_option_failure_is_reported_typed_at_the_engine() {
    let (mut decision, _) = active_engine_decision("a");
    let failed = decision.apply(
        Duration::from_millis(220),
        Event::SearchFailed {
            engine: id("a"),
            error: EngineError::RejectedOption {
                name: "Hash".into(),
                reason: OptionRejection::OutOfRange,
            },
        },
    );
    assert!(failed.changed);
    assert_eq!(
        snapshot_engine(&decision.snapshot(), "a").status,
        EngineStatus::Failed(EngineError::RejectedOption {
            name: "Hash".into(),
            reason: OptionRejection::OutOfRange,
        })
    );
}

#[test]
fn toggle_all_turns_every_engine_on_and_off_and_empty_toggles_nothing() {
    let mut decision = decision_with(&["a", "b"]);
    let all_on = command(&mut decision, 0, Command::ToggleAll);
    assert!(all_on.changed);
    assert!(
        decision
            .snapshot()
            .engines
            .iter()
            .all(|engine| engine.enabled)
    );
    let all_off = command(&mut decision, 10, Command::ToggleAll);
    assert!(all_off.changed);
    assert!(
        decision
            .snapshot()
            .engines
            .iter()
            .all(|engine| !engine.enabled)
    );
    let mut empty = Decision::new(path_at(start_position()), Vec::new());
    assert!(empty.snapshot().engines.is_empty());
    assert!(!command(&mut empty, 0, Command::ToggleAll).changed);
}

#[test]
fn set_all_enabled_retries_failed_engines() {
    let mut decision = decision_with(&["a", "b"]);
    assert!(command(&mut decision, 0, Command::SetAllEnabled(true)).changed);
    decision.apply(
        Duration::from_millis(30),
        Event::SearchFailed {
            engine: id("a"),
            error: EngineError::NotExecutable(PathBuf::from("/a")),
        },
    );
    let retry = command(&mut decision, 40, Command::SetAllEnabled(true));
    assert!(retry.changed);
    assert_eq!(
        snapshot_engine(&decision.snapshot(), "a").status,
        EngineStatus::Starting
    );
}

#[test]
fn revoking_permission_stops_engines_and_ignores_further_timers() {
    let (mut decision, token) = active_engine_decision("a");
    let revoke = command(&mut decision, 200, Command::SetPermission(false));
    assert!(revoke.changed);
    assert!(revoke.effects.iter().any(|effect| {
        matches!(effect, Effect::CancelSearch { token: current, .. } if *current == token)
    }));
    assert!(
        revoke
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::CloseActor { .. }))
    );
    let snapshot = decision.snapshot();
    assert!(!snapshot.allowed);
    let engine = snapshot_engine(&snapshot, "a");
    assert!(engine.enabled);
    assert_eq!(engine.status, EngineStatus::Off);
    assert!(!command(&mut decision, 210, Command::SetPermission(false)).changed);
    let denied_tick = decision.apply(Duration::from_secs(1), Event::Tick);
    assert!(denied_tick.effects.is_empty());
    let denied_failure = decision.apply(
        Duration::from_millis(300),
        Event::SearchFailed {
            engine: id("a"),
            error: EngineError::Silent,
        },
    );
    assert!(!denied_failure.changed);
}

#[test]
fn granting_permission_resumes_enabled_engines_after_the_debounce() {
    let (mut decision, _) = active_engine_decision("a");
    command(&mut decision, 200, Command::SetPermission(false));
    let grant = command(&mut decision, 300, Command::SetPermission(true));
    assert!(grant.changed);
    assert!(decision.snapshot().allowed);
    assert_eq!(
        snapshot_engine(&decision.snapshot(), "a").status,
        EngineStatus::Starting
    );
    let due = decision.apply(Duration::from_millis(400), Event::Tick);
    only_start(&due);
}

#[test]
fn disabled_engine_keeps_cached_lines_with_off_status() {
    let (mut decision, token) = active_engine_decision("a");
    decision.apply(
        Duration::from_millis(100),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 6, 30)],
        }),
    );
    let off = command(
        &mut decision,
        110,
        Command::SetEnabled {
            engine: id("a"),
            enabled: false,
        },
    );
    assert!(off.changed);
    let snapshot = decision.snapshot();
    let engine = snapshot_engine(&snapshot, "a");
    assert!(!engine.enabled);
    assert_eq!(engine.status, EngineStatus::Off);
    assert_eq!(engine.lines.lines()[0].depth, 6);
}

#[test]
fn failed_error_values_clone_through_snapshots_and_helpers() {
    let errors = vec![
        EngineError::NotFound(PathBuf::from("/missing")),
        EngineError::NotExecutable(PathBuf::from("/plain")),
        EngineError::NotAnEngine,
        EngineError::Cancelled,
        EngineError::Silent,
        EngineError::Crashed {
            stderr: vec!["err".into()],
            stdout: vec!["out".into()],
        },
        EngineError::RejectedOption {
            name: "Hash".into(),
            reason: OptionRejection::WrongType,
        },
        EngineError::InvalidRequest,
    ];
    for error in &errors {
        assert_eq!(&error.clone(), error);
    }
    let mut decision = decision_with(&["a"]);
    command(
        &mut decision,
        0,
        Command::SetEnabled {
            engine: id("a"),
            enabled: true,
        },
    );
    let out = decision.apply(
        Duration::from_millis(10),
        Event::SearchFailed {
            engine: id("a"),
            error: EngineError::Crashed {
                stderr: vec!["err".into()],
                stdout: vec!["out".into()],
            },
        },
    );
    assert!(out.changed);
    let snapshot = decision.snapshot();
    let failed = snapshot_engine(&snapshot, "a");
    assert_eq!(
        failed.status,
        EngineStatus::Failed(EngineError::Crashed {
            stderr: vec!["err".into()],
            stdout: vec!["out".into()]
        })
    );
    assert_eq!(failed.lines.position(), &start_position());
    assert!(failed.lines.lines().is_empty());
}

#[test]
fn shown_line_variants_report_position_and_lines() {
    let other = other_position();
    let ready = ShownLines::Ready {
        position: other.clone(),
        lines: vec![other_line(1, 3, 20)],
    };
    assert_eq!(ready.position(), &other);
    assert_eq!(ready.lines().len(), 1);
    for variant in [
        ShownLines::NoLegalMoves {
            position: other.clone(),
        },
        ShownLines::Waiting {
            position: other.clone(),
        },
        ShownLines::Empty {
            position: other.clone(),
        },
    ] {
        assert_eq!(variant.position(), &other);
        assert!(variant.lines().is_empty());
    }
}

#[test]
fn result_cache_is_lru_bounded_and_updates_existing_entries() {
    let mut cache = ResultCache::with_limit(2);
    let key = |name: &str| CacheKey {
        position: start_position(),
        history: Vec::new(),
        engine: id(name),
        settings: SearchSettings::default(),
    };
    let entry = |depth: u32| CacheEntry::new(BTreeMap::from([(1, start_line(1, depth, 0))]), false);
    cache.put(key("a"), entry(1));
    cache.put(key("b"), entry(2));
    assert_eq!(cache.get(&key("a")).unwrap().lines[&1].depth, 1);
    cache.put(key("c"), entry(3));
    assert!(cache.get(&key("b")).is_none());
    assert_eq!(cache.get(&key("a")).unwrap().lines[&1].depth, 1);
    cache.put(
        key("a"),
        CacheEntry::new(BTreeMap::from([(1, start_line(1, 9, 0))]), true),
    );
    assert!(cache.get(&key("a")).unwrap().finished);
    assert_eq!(cache.get(&key("a")).unwrap().lines[&1].depth, 9);
    assert_eq!(ResultCache::with_limit(0).get(&key("a")), None);
}

#[test]
fn default_cache_keeps_the_last_thirty_two_results() {
    let mut cache = ResultCache::new();
    let entry = |depth: u32| CacheEntry::new(BTreeMap::from([(1, start_line(1, depth, 0))]), false);
    for index in 0..32_u32 {
        cache.put(
            CacheKey {
                position: start_position(),
                history: Vec::new(),
                engine: EngineId::new(format!("e{index}")),
                settings: SearchSettings::default(),
            },
            entry(index),
        );
    }
    let key = |name: &str| CacheKey {
        position: start_position(),
        history: Vec::new(),
        engine: EngineId::new(name),
        settings: SearchSettings::default(),
    };
    cache.put(key("extra"), entry(99));
    assert_eq!(CACHE_CAPACITY, 32);
    assert!(cache.get(&key("e0")).is_none());
    assert!(cache.get(&key("e1")).is_some());
    assert!(cache.get(&key("extra")).is_some());
}

#[test]
fn delayed_deadlines_are_minimum_and_unscheduled_engines_have_none() {
    let mut decision = Decision::new(path_at(start_position()), vec![config("a"), config("b")]);
    command(
        &mut decision,
        0,
        Command::SetEnabled {
            engine: id("a"),
            enabled: true,
        },
    );
    command(
        &mut decision,
        10,
        Command::SetEnabled {
            engine: id("b"),
            enabled: true,
        },
    );
    assert_eq!(decision.next_deadline(), Some(Duration::from_millis(100)));
    let tick = decision.apply(Duration::from_millis(100), Event::Tick);
    assert!(
        tick.effects
            .iter()
            .all(|effect| matches!(effect, Effect::StartSearch(_)))
    );
    let first = only_start(&tick);
    assert_eq!(first.engine, id("a"));
    let tick_b = decision.apply(Duration::from_millis(110), Event::Tick);
    let second = only_start(&tick_b);
    assert_eq!(second.engine, id("b"));
}

#[test]
fn start_tick_clears_a_deadline_when_the_engine_can_no_longer_start() {
    let mut decision = decision_with(&["a"]);
    command(
        &mut decision,
        0,
        Command::SetEnabled {
            engine: id("a"),
            enabled: true,
        },
    );
    command(&mut decision, 10, Command::SetPermission(false));
    let tick = decision.apply(Duration::from_millis(100), Event::Tick);
    assert!(tick.effects.is_empty());
    assert_eq!(decision.next_deadline(), None);
}

#[test]
fn timers_clear_pending_work_when_conditions_are_no_longer_met() {
    let mut decision = decision_with(&["a"]);
    decision.engines[0].pending_start = Some(Duration::from_millis(50));
    decision.engines[0].enabled = false;
    let tick = decision.apply(Duration::from_millis(100), Event::Tick);
    assert!(tick.effects.is_empty());
    assert_eq!(decision.next_deadline(), None);
    decision.engines[0].pending_flush = Some(Duration::from_millis(120));
    decision.engines[0].lines_dirty = false;
    let flush = decision.apply(Duration::from_millis(130), Event::Tick);
    assert!(!flush.changed);
    assert_eq!(decision.next_deadline(), None);
}

#[test]
fn lines_with_changed_current_settings_or_position_are_rejected() {
    let (mut decision, token) = active_engine_decision("a");
    decision.engines[0].config.settings.lines = MultiPv::new(2).unwrap();
    let changed_settings = decision.apply(
        Duration::from_millis(100),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 5, 10)],
        }),
    );
    assert!(!changed_settings.changed);
    let (mut decision, token) = active_engine_decision("a");
    decision.shown = path_at(other_position());
    let moved = decision.apply(
        Duration::from_millis(100),
        Event::Lines(LineReport {
            engine: id("a"),
            token,
            lines: vec![start_line(1, 5, 10)],
        }),
    );
    assert!(!moved.changed);
}

#[test]
fn line_events_without_an_active_search_are_ignored() {
    let mut decision = decision_with(&["a"]);
    let out = decision.apply(
        Duration::from_millis(0),
        Event::Lines(LineReport {
            engine: id("a"),
            token: SearchToken(1),
            lines: vec![start_line(1, 2, 0)],
        }),
    );
    assert!(!out.changed);
    let started = decision.apply(
        Duration::from_millis(0),
        Event::SearchStarted(EngineSearch {
            engine: id("a"),
            token: SearchToken(1),
        }),
    );
    assert!(!started.changed);
    let ended = decision.apply(
        Duration::from_millis(0),
        Event::SearchEnded(EngineSearch {
            engine: id("a"),
            token: SearchToken(1),
        }),
    );
    assert!(!ended.changed);
}

// --- evaluation and arrow helpers ----------------------------------------

fn eval_line(moves: &[(&str, &str)], win_chance: f64) -> EvalLine {
    EvalLine {
        pv: moves
            .iter()
            .map(|(from, to)| manual_move(from, to))
            .collect(),
        win_chance,
    }
}

#[test]
fn bar_evaluation_maps_centipawns_from_white_view_and_clamps() {
    let equal = evaluate_bar(Score::Centipawns(0));
    assert!((equal.white_percent - 50.0).abs() < 0.0001);
    assert_eq!(equal.mate, None);
    let winning = evaluate_bar(Score::Centipawns(100));
    assert!((winning.white_percent - 59.102_59).abs() < 0.001);
    let losing = evaluate_bar(Score::Centipawns(-100));
    assert!((losing.white_percent - 40.897_41).abs() < 0.001);
    let extreme = evaluate_bar(Score::Centipawns(1_000));
    assert!((extreme.white_percent - 97.544_74).abs() < 0.001);
    let clamped_high = evaluate_bar(Score::Centipawns(5_000));
    assert!((clamped_high.white_percent - extreme.white_percent).abs() < 0.001);
    let low = evaluate_bar(Score::Centipawns(-1_000));
    assert!((low.white_percent - 2.455_26).abs() < 0.001);
}

#[test]
fn bar_evaluation_reports_mate_distances() {
    let mate = evaluate_bar(Score::Mate(3));
    assert_eq!(
        mate,
        BarEvaluation {
            white_percent: 100.0,
            mate: Some(3)
        }
    );
    let mated = evaluate_bar(Score::Mate(-2));
    assert_eq!(
        mated,
        BarEvaluation {
            white_percent: 0.0,
            mate: Some(-2)
        }
    );
    assert_eq!(evaluate_bar(Score::Mate(0)).white_percent, 0.0);
}

#[test]
fn arrows_keep_priority_slots_and_unique_moves() {
    let engines = BTreeMap::from([
        (4, vec![eval_line(&[("a2", "a3")], 50.0)]),
        (1, vec![eval_line(&[("e2", "e4")], 50.0)]),
        (
            0,
            vec![
                eval_line(&[("e2", "e4")], 52.0),
                eval_line(&[("d2", "d4")], 48.0),
                eval_line(&[("c2", "c4")], 46.0),
            ],
        ),
    ]);
    let arrows = build_eval_arrows(&engines, false);
    assert_eq!(arrows.len(), 4);
    assert_eq!(
        (arrows[0].from, arrows[0].to, arrows[0].slot),
        (square("e2"), square("e4"), 0)
    );
    assert_eq!(arrows[1].slot, 0);
    assert_eq!(arrows[2].slot, 0);
    assert_eq!(arrows[3].slot, 4);
    assert_eq!(arrows[3].from, square("a2"));
}

#[test]
fn arrows_report_best_flag_and_win_chance_loss() {
    let engines = BTreeMap::from([(
        0,
        vec![
            eval_line(&[("e2", "e4")], 52.0),
            eval_line(&[("d2", "d4")], 48.0),
            eval_line(&[("c2", "c4")], 46.0),
        ],
    )]);
    let arrows = build_eval_arrows(&engines, false);
    assert!(arrows[0].best);
    assert_eq!(arrows[0].win_chance_loss, 0.0);
    assert!(!arrows[1].best);
    assert_eq!(arrows[1].win_chance_loss, 4.0);
    assert_eq!(arrows[2].win_chance_loss, 6.0);
}

#[test]
fn consecutive_arrows_follow_up_to_three_moves_of_the_same_piece() {
    let engines = BTreeMap::from([(
        0,
        vec![
            eval_line(
                &[
                    ("e2", "e4"),
                    ("a7", "a6"),
                    ("e4", "e5"),
                    ("a6", "a5"),
                    ("e5", "e6"),
                    ("h7", "h6"),
                    ("e6", "e7"),
                ],
                52.0,
            ),
            eval_line(&[("d2", "d4"), ("b7", "b6"), ("d4", "d5")], 50.0),
        ],
    )]);
    let moves: Vec<(Square, Square)> = build_eval_arrows(&engines, true)
        .into_iter()
        .map(|arrow| (arrow.from, arrow.to))
        .collect();
    assert_eq!(
        moves,
        vec![
            (square("e2"), square("e4")),
            (square("e4"), square("e5")),
            (square("e5"), square("e6")),
            (square("d2"), square("d4")),
        ]
    );
    let mut broken = engines;
    broken.get_mut(&0).unwrap()[0].pv[2] = manual_move("d2", "d4");
    assert_eq!(build_eval_arrows(&broken, true).len(), 2);
}

#[test]
fn arrows_break_on_chain_gaps_drops_and_duplicates_and_keep_promotions() {
    let mut engines = BTreeMap::from([(
        0,
        vec![eval_line(
            &[
                ("e2", "e4"),
                ("e7", "e5"),
                ("e4", "e5"),
                ("d7", "d5"),
                ("d2", "d4"),
            ],
            50.0,
        )],
    )]);
    let arrows = build_eval_arrows(&engines, true);
    assert_eq!(arrows.len(), 2);
    engines.get_mut(&0).unwrap()[0].pv = vec![
        manual_move("e2", "e4"),
        manual_move("e7", "e5"),
        Move::Put {
            role: Role::Knight,
            to: square("d4"),
        },
    ];
    assert_eq!(build_eval_arrows(&engines, true).len(), 1);
    engines.get_mut(&0).unwrap()[0].pv = vec![manual_move("a7", "a8"), manual_move("a8", "a8")];
    engines.get_mut(&0).unwrap()[0].pv[0] = Move::Normal {
        role: Role::Pawn,
        from: square("a7"),
        capture: None,
        to: square("a8"),
        promotion: Some(Role::Queen),
    };
    assert_eq!(build_eval_arrows(&engines, true)[0].to, square("a8"));
    engines.get_mut(&0).unwrap()[0].pv = vec![manual_move("e2", "e4"), manual_move("e4", "e5")];
    let duplicate = BTreeMap::from([(
        0,
        vec![
            eval_line(&[("e2", "e4")], 50.0),
            eval_line(&[("e2", "e4")], 49.0),
            eval_line(&[("e2", "e8")], 48.0),
        ],
    )]);
    assert_eq!(build_eval_arrows(&duplicate, false).len(), 2);
}

#[test]
fn arrows_skip_empty_lines_and_pass_larger_slots_through() {
    let engine = BTreeMap::from([(0, vec![clear_line()])]);
    assert_eq!(build_eval_arrows(&engine, false).len(), 0);
    let engines = BTreeMap::from([(4, vec![eval_line(&[("a2", "a3")], 50.0)])]);
    let arrows = build_eval_arrows(&engines, false);
    assert_eq!(arrows.len(), 1);
    assert_eq!(arrows[0].slot, 4);
}

fn clear_line() -> EvalLine {
    EvalLine {
        pv: Vec::new(),
        win_chance: 50.0,
    }
}

#[test]
fn arrows_for_lines_filter_far_lines_and_use_white_win_chance() {
    let best = search_line(1, 10, 100, vec![uci_move(&start_position(), "e2e4")]);
    let close = search_line(2, 10, 95, vec![uci_move(&start_position(), "d2d4")]);
    let far = search_line(3, 10, -500, vec![uci_move(&start_position(), "c2c4")]);
    let lines = vec![best.clone(), close, far];
    let engines = BTreeMap::from([(0_usize, lines.as_slice())]);
    let arrows = arrows_for_lines(&engines, false);
    assert_eq!(arrows.len(), 2);
    assert_eq!(arrows[0].from, square("e2"));
    assert_eq!(arrows[1].from, square("d2"));
    assert!(arrows_for_lines(&BTreeMap::from([(0_usize, &[][..])]), true).is_empty());
    let mapped = EvalLine::from_search_line(&best);
    assert_eq!(mapped.pv.len(), 1);
    assert!(mapped.win_chance > 50.0);
}

#[test]
fn black_blunders_are_no_near_best_arrows() {
    let black = position("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1");
    let lines = [
        search_line(1, 10, -100, vec![uci_move(&black, "e7e5")]),
        search_line(2, 10, -60, vec![uci_move(&black, "c7c5")]),
        search_line(3, 10, 500, vec![uci_move(&black, "g7g5")]),
    ];
    let arrows = arrows_for_lines(&BTreeMap::from([(0_usize, &lines[..])]), false);
    let targets: Vec<_> = arrows.iter().map(|arrow| arrow.to).collect();
    assert_eq!(targets, [square("e5"), square("c5")]);
    assert!(arrows[1].win_chance_loss > 0.0);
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

async fn wait_engine_has_lines(analysis: &Analysis, name: &str) {
    wait_snapshot(analysis, |snapshot| {
        snapshot
            .engine(&id(name))
            .is_some_and(|engine| !engine.lines.lines().is_empty())
    })
    .await;
}

async fn wait_engine_settings(analysis: &Analysis, name: &str, settings: &SearchSettings) {
    wait_snapshot(analysis, |snapshot| {
        snapshot
            .engine(&id(name))
            .is_some_and(|engine| &engine.settings == settings)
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

async fn wait_cancelled(state: &FakeState, name: &str) {
    wait_for(state, |state| {
        state
            .lock()
            .cancelled
            .iter()
            .any(|(path, _)| has_engine_name(path, name))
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

// --- driver tests ---------------------------------------------------------

#[tokio::test(start_paused = true)]
async fn several_engines_stream_and_turning_one_off_ends_its_process() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    enable_engines(&analysis, &state, &["a", "b"]).await;
    {
        let inner = state.lock();
        assert_eq!(inner.launches.len(), 2);
        assert_eq!(inner.configures.len(), 0);
        assert_eq!(inner.searches.len(), 2);
    }
    state.emit("a", vec![start_line(1, 5, 35)]);
    state.emit("b", vec![start_line(1, 6, -20)]);
    wait_engine_has_lines(&analysis, "a").await;
    wait_engine_has_lines(&analysis, "b").await;
    let snapshot = analysis.snapshot();
    assert_eq!(
        snapshot.engine(&id("a")).unwrap().lines.lines()[0].score,
        Score::Centipawns(35)
    );
    assert_eq!(
        snapshot.engine(&id("b")).unwrap().status,
        EngineStatus::Running
    );
    analysis.toggle_engine(&id("a")).unwrap();
    wait_engine_status(&analysis, "a", EngineStatus::Off).await;
    assert!(!analysis.snapshot().engine(&id("a")).unwrap().enabled);
    wait_dropped(&state, "a").await;
    assert!(state.active_names().iter().any(|name| name == "b"));
    assert!(
        !analysis
            .snapshot()
            .engine(&id("b"))
            .unwrap()
            .lines
            .lines()
            .is_empty()
    );
    analysis.set_all_enabled(false);
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engines
            .iter()
            .all(|engine| !engine.enabled && engine.status == EngineStatus::Off)
    })
    .await;
    wait_for(&state, |state| state.active_names().is_empty()).await;
    wait_dropped(&state, "b").await;
}

#[tokio::test(start_paused = true)]
async fn navigation_reuses_the_process_and_only_searches_the_last_position() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    state.emit("a", vec![start_line(1, 4, 20)]);
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines().len() == 1)
    })
    .await;
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == other_position()).await;
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines().is_empty())
    })
    .await;
    wait_for(&state, |state| state.lock().cancelled.len() == 1).await;
    {
        let inner = state.lock();
        assert_eq!(inner.cancelled[0].1, start_position());
    }
    advance(40).await;
    analysis.navigate(path_at(third_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == third_position()).await;
    advance(80).await;
    assert_eq!(state.lock().searches.len(), 1);
    advance(20).await;
    wait_for(&state, |state| state.lock().searches.len() == 2).await;
    {
        let inner = state.lock();
        assert_eq!(inner.searches[1].1.position, third_position());
        assert_eq!(inner.launches.len(), 1);
    }
    wait_for(&state, |state| {
        state.active_names().iter().any(|name| name == "a")
    })
    .await;
    state.emit("a", vec![line_in(&third_position(), (1, 5, 25), &["b1b2"])]);
    wait_snapshot(&analysis, |snapshot| {
        snapshot.engine(&id("a")).is_some_and(|engine| {
            engine.lines.lines().len() == 1 && engine.lines.position() == &third_position()
        })
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn cached_finished_results_show_at_once_and_skip_searching_again() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    state.emit("a", vec![start_line(1, 5, 30)]);
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines().len() == 1)
    })
    .await;
    state.finish("a");
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.status == EngineStatus::Finished)
    })
    .await;
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == other_position()).await;
    advance(100).await;
    wait_for(&state, |state| {
        state
            .active_request("a")
            .is_some_and(|request| request.position == other_position())
    })
    .await;
    state.finish("a");
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == other_position()
            && snapshot
                .engine(&id("a"))
                .is_some_and(|engine| engine.status == EngineStatus::Finished)
    })
    .await;
    analysis.navigate(path_at(start_position()));
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == start_position()
            && snapshot.engine(&id("a")).is_some_and(|engine| {
                engine.status == EngineStatus::Finished
                    && engine.lines.lines().len() == 1
                    && engine.lines.lines()[0].depth == 5
            })
    })
    .await;
    let searches = state.lock().searches.len();
    advance(300).await;
    assert_eq!(state.lock().searches.len(), searches);
    assert_eq!(state.lock().launches.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn partial_cache_is_continued_without_shallower_lines() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    state.emit("a", vec![start_line(1, 5, 30)]);
    wait_engine_depth(&analysis, "a", 5).await;
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == other_position()).await;
    advance(100).await;
    wait_request(&state, "a", |request| request.position == other_position()).await;
    analysis.navigate(path_at(start_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == start_position()).await;
    wait_engine_depth(&analysis, "a", 5).await;
    advance(100).await;
    wait_request(&state, "a", |request| request.position == start_position()).await;
    state.emit("a", vec![start_line(1, 3, 10)]);
    settle().await;
    assert_eq!(
        snapshot_engine(&analysis.snapshot(), "a").lines.lines()[0].depth,
        5
    );
    state.emit("a", vec![start_line(1, 7, 40)]);
    wait_engine_depth(&analysis, "a", 7).await;
    state.finish("a");
    wait_engine_status(&analysis, "a", EngineStatus::Finished).await;
    assert_eq!(
        snapshot_engine(&analysis.snapshot(), "a").lines.lines()[0].depth,
        7
    );
    assert_eq!(state.lock().launches.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn failed_engine_reports_reason_while_other_continues() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    enable_engines(&analysis, &state, &["a", "b"]).await;
    state.fail(
        "a",
        EngineError::Crashed {
            stderr: vec!["boom".into()],
            stdout: Vec::new(),
        },
    );
    wait_engine_status(
        &analysis,
        "a",
        EngineStatus::Failed(EngineError::Crashed {
            stderr: vec!["boom".into()],
            stdout: Vec::new(),
        }),
    )
    .await;
    wait_dropped(&state, "a").await;
    assert_eq!(state.active_names(), vec!["b".to_string()]);
    let searches = state.lock().searches.len();
    advance(300).await;
    assert_eq!(state.lock().searches.len(), searches);
    assert_eq!(
        state
            .lock()
            .launches
            .iter()
            .filter(|path| has_engine_name(path, "a"))
            .count(),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn retrying_failed_engine_starts_a_fresh_process() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    enable_engines(&analysis, &state, &["a", "b"]).await;
    state.fail("a", EngineError::Silent);
    wait_engine_status(&analysis, "a", EngineStatus::Failed(EngineError::Silent)).await;
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == other_position()
            && snapshot
                .engine(&id("a"))
                .is_some_and(|engine| matches!(engine.status, EngineStatus::Failed(_)))
    })
    .await;
    advance(100).await;
    wait_request(&state, "b", |request| request.position == other_position()).await;
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_engine_status(&analysis, "a", EngineStatus::Starting).await;
    advance(100).await;
    wait_request(&state, "a", |request| request.position == other_position()).await;
    assert_eq!(
        state
            .lock()
            .launches
            .iter()
            .filter(|path| has_engine_name(path, "a"))
            .count(),
        2
    );
}

fn hashed_settings(lines: u16, hash: i64) -> SearchSettings {
    SearchSettings {
        lines: MultiPv::new(lines).unwrap(),
        limit: SearchLimit::Depth(12),
        options: vec![spin("Threads", 2), spin("Hash", hash)],
    }
}

async fn enable_rejected_hash(state: &FakeState, analysis: &Analysis) {
    state.set_script(
        "a",
        FakeScript {
            reject_option: Some(("Hash".into(), OptionRejection::OutOfRange)),
            ..FakeScript::default()
        },
    );
    enable_engines(analysis, state, &["a", "b"]).await;
    analysis
        .set_settings(&id("a"), hashed_settings(2, 2048))
        .unwrap();
    wait_engine_settings(analysis, "a", &hashed_settings(2, 2048)).await;
    wait_cancelled(state, "a").await;
    advance(100).await;
    wait_engine_status(
        analysis,
        "a",
        EngineStatus::Failed(EngineError::RejectedOption {
            name: "Hash".into(),
            reason: OptionRejection::OutOfRange,
        }),
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn invalid_option_fails_at_that_engine_and_other_engine_continues() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    enable_rejected_hash(&state, &analysis).await;
    wait_for(&state, |state| {
        state.active_names() == vec!["b".to_string()]
    })
    .await;
    let inner = state.lock();
    assert_eq!(inner.launches.len(), 2);
    let hash = inner.configures.iter().find(|(path, options)| {
        has_engine_name(path, "a") && options.iter().any(|option| option.name() == "Hash")
    });
    assert!(hash.is_some());
}

#[tokio::test(start_paused = true)]
async fn failed_engine_keeps_failed_status_on_settings_change_and_retries_fresh() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    enable_rejected_hash(&state, &analysis).await;
    let valid = hashed_settings(2, 32);
    analysis.set_settings(&id("a"), valid.clone()).unwrap();
    wait_engine_settings(&analysis, "a", &valid).await;
    assert!(matches!(
        snapshot_engine(&analysis.snapshot(), "a").status,
        EngineStatus::Failed(_)
    ));
    advance(200).await;
    assert_eq!(state.lock().launches.len(), 2);
    state.set_script("a", FakeScript::default());
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_engine_status(&analysis, "a", EngineStatus::Starting).await;
    advance(100).await;
    wait_request(&state, "a", |request| {
        request.position == start_position()
            && request.multipv.get() == 2
            && request.limit == crate::run_engine::SearchLimit::Depth(12)
    })
    .await;
    assert_eq!(
        state
            .lock()
            .launches
            .iter()
            .filter(|path| has_engine_name(path, "a"))
            .count(),
        2
    );
}

#[tokio::test(start_paused = true)]
async fn valid_settings_change_applies_to_running_engine_in_same_process() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    let settings = SearchSettings {
        lines: MultiPv::new(1).unwrap(),
        limit: SearchLimit::MoveTime(Duration::from_millis(500)),
        options: vec![spin("Threads", 4)],
    };
    analysis.set_settings(&id("a"), settings.clone()).unwrap();
    wait_engine_settings(&analysis, "a", &settings).await;
    wait_cancelled(&state, "a").await;
    advance(100).await;
    wait_request(&state, "a", |request| {
        request.limit == crate::run_engine::SearchLimit::MoveTime(Duration::from_millis(500))
    })
    .await;
    assert_eq!(state.lock().launches.len(), 1);
    let configured = state.lock().configures.iter().any(|(path, options)| {
        has_engine_name(path, "a") && options.iter().any(|option| option.name() == "Threads")
    });
    assert!(configured);
}

#[tokio::test(start_paused = true)]
async fn positions_without_legal_moves_never_launch_or_search_an_engine() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], mate_position());
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == mate_position()
            && snapshot.engine(&id("a")).is_some_and(|engine| {
                engine.enabled
                    && matches!(engine.lines, ShownLines::NoLegalMoves { .. })
                    && engine.status == EngineStatus::Finished
            })
    })
    .await;
    advance(300).await;
    assert!(state.lock().launches.is_empty());
    assert!(state.lock().searches.is_empty());
    analysis.navigate(path_at(start_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == start_position()).await;
    advance(100).await;
    wait_for(&state, |state| {
        state.active_names().iter().any(|name| name == "a")
    })
    .await;
    state.emit("a", vec![start_line(1, 5, 10)]);
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines().len() == 1)
    })
    .await;
    analysis.navigate(path_at(stalemate_position()));
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == stalemate_position()
            && snapshot.engine(&id("a")).is_some_and(|engine| {
                matches!(engine.lines, ShownLines::NoLegalMoves { .. })
                    && engine.lines.lines().is_empty()
            })
    })
    .await;
    wait_for(&state, |state| state.active_names().is_empty()).await;
    advance(300).await;
    assert_eq!(state.lock().searches.len(), 1);
    assert_eq!(state.lock().launches.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn revoking_permission_and_granting_it_back_restarts_with_a_fresh_process() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            close_hangs: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    let engine_file = PathBuf::from(engine_path("a"));
    analysis.set_permission(false);
    wait_snapshot(&analysis, |snapshot| {
        !snapshot.allowed
            && snapshot
                .engine(&id("a"))
                .is_some_and(|engine| engine.status == EngineStatus::Off)
    })
    .await;
    wait_for(&state, |state| {
        state.lock().closes_started.contains(&engine_file)
    })
    .await;
    assert!(!state.lock().dropped.contains(&engine_file));
    advance(1000).await;
    wait_for(&state, |state| state.lock().dropped.contains(&engine_file)).await;
    assert!(state.active_names().is_empty());
    state.set_script("a", FakeScript::default());
    analysis.set_permission(true);
    wait_engine_status(&analysis, "a", EngineStatus::Starting).await;
    advance(100).await;
    wait_for(&state, |state| state.lock().launches.len() == 2).await;
    wait_for(&state, |state| {
        state.active_names().iter().any(|name| name == "a")
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn shutdown_resolves_only_after_engine_processes_end() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            close_hangs: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    let mut stopped = Box::pin(analysis.shutdown());
    assert!(stopped.as_mut().now_or_never().is_none());
    let engine_file = PathBuf::from(engine_path("a"));
    wait_for(&state, |state| {
        state.lock().closes_started.contains(&engine_file)
    })
    .await;
    assert!(stopped.as_mut().now_or_never().is_none());
    advance(1000).await;
    wait_for(&state, |state| state.lock().dropped.contains(&engine_file)).await;
    settle().await;
    assert!(stopped.as_mut().now_or_never().is_some());
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn dropping_analysis_ends_hanging_processes_in_bounded_time() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            close_hangs: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    let shared = Arc::clone(&analysis.shared);
    let engine_file = PathBuf::from(engine_path("a"));
    drop(analysis);
    settle().await;
    advance(1000).await;
    wait_for(&state, |state| state.lock().dropped.contains(&engine_file)).await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn dropping_during_launch_cancels_the_launch_without_a_process() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            launch_waits_cancel: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_for(&state, |state| state.lock().launches.len() == 1).await;
    let cancel = state.lock().launch_cancels.last().cloned().unwrap();
    assert!(!cancel.is_cancelled());
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    assert!(cancel.is_cancelled());
    settle().await;
    assert_eq!(state.lock().launches.len(), 1);
    assert!(state.lock().dropped.is_empty());
    assert!(state.lock().closes_started.is_empty());
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn dropping_during_configure_bounds_a_hanging_close() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            configure_hangs: true,
            close_hangs: true,
            ..FakeScript::default()
        },
    );
    let settings = SearchSettings {
        options: vec![spin("Threads", 2)],
        ..SearchSettings::default()
    };
    let analysis = analysis_with(
        &state,
        vec![config_with_settings("a", settings)],
        start_position(),
    );
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_for(&state, |state| state.lock().configures.len() == 1).await;
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    let path = PathBuf::from(engine_path("a"));
    wait_for(&state, |state| state.lock().closes_started.contains(&path)).await;
    advance(1000).await;
    wait_for(&state, |state| state.lock().dropped.contains(&path)).await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn launch_faults_become_failed_with_their_reason() {
    let state = Arc::new(FakeState::default());
    let faults = [
        ("n", FakeFault::NotFound),
        ("x", FakeFault::NotExecutable),
        ("u", FakeFault::NotAnEngine),
        ("s", FakeFault::Silent),
        ("c", FakeFault::Crashed),
    ];
    for (name, fault) in faults {
        state.set_script(
            name,
            FakeScript {
                launch_fault: Some(fault),
                ..FakeScript::default()
            },
        );
    }
    let configs: Vec<EngineConfig> = faults.iter().map(|(name, _)| config(name)).collect();
    let analysis = analysis_with(&state, configs, start_position());
    analysis.set_all_enabled(true);
    wait_snapshot(&analysis, |snapshot| {
        snapshot.engines.iter().all(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    for (name, fault) in faults {
        let error = fault.error(Path::new(&engine_path(name)));
        wait_engine_status(&analysis, name, EngineStatus::Failed(error)).await;
    }
    advance(300).await;
    assert_eq!(state.lock().launches.len(), 5);
}

#[tokio::test(start_paused = true)]
async fn shutdown_resolves_after_an_actor_panics() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "p",
        FakeScript {
            panic_launch: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("p")], start_position());
    analysis.set_engine_enabled(&id("p"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("p"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_engine_status(
        &analysis,
        "p",
        EngineStatus::Failed(EngineError::Crashed {
            stderr: Vec::new(),
            stdout: Vec::new(),
        }),
    )
    .await;
    let mut stopped = Box::pin(analysis.shutdown());
    assert!(stopped.as_mut().now_or_never().is_some());
    assert_eq!(analysis.shared.actor_count(), 0);
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn actor_panic_becomes_failed_crashed() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "p",
        FakeScript {
            panic_launch: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("p")], start_position());
    analysis.set_engine_enabled(&id("p"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("p"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_engine_status(
        &analysis,
        "p",
        EngineStatus::Failed(EngineError::Crashed {
            stderr: Vec::new(),
            stdout: Vec::new(),
        }),
    )
    .await;
    assert_eq!(state.lock().launches.len(), 1);
    let _ = EngineStatus::Failed(FakeFault::NotAnEngine.error(Path::new("x")));
}

#[tokio::test(start_paused = true)]
async fn silent_engine_during_cancel_fails_and_does_not_restart_alone() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            silent_on_cancel: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == other_position()
            && snapshot
                .engine(&id("a"))
                .is_some_and(|engine| engine.status == EngineStatus::Failed(EngineError::Silent))
    })
    .await;
    advance(500).await;
    assert_eq!(state.lock().searches.len(), 1);
    assert_eq!(state.lock().launches.len(), 1);
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.status == EngineStatus::Starting)
    })
    .await;
    advance(100).await;
    wait_for(&state, |state| {
        state
            .active_request("a")
            .is_some_and(|request| request.position == other_position())
    })
    .await;
    assert_eq!(state.lock().launches.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn line_updates_are_throttled_to_newest_per_window() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    state.emit("a", vec![start_line(1, 1, 0)]);
    wait_snapshot(&analysis, |snapshot| {
        snapshot.engine(&id("a")).is_some_and(|engine| {
            engine
                .lines
                .lines()
                .first()
                .is_some_and(|line| line.depth == 1)
        })
    })
    .await;
    for depth in 2..=6 {
        state.emit("a", vec![start_line(1, depth, 0)]);
        settle().await;
        assert_eq!(
            snapshot_engine(&analysis.snapshot(), "a").lines.lines()[0].depth,
            1
        );
    }
    advance(99).await;
    assert_eq!(
        snapshot_engine(&analysis.snapshot(), "a").lines.lines()[0].depth,
        1
    );
    advance(1).await;
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines()[0].depth == 6)
    })
    .await;
    state.emit("a", vec![start_line(1, 7, 0)]);
    settle().await;
    assert_eq!(
        snapshot_engine(&analysis.snapshot(), "a").lines.lines()[0].depth,
        6
    );
    advance(100).await;
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.lines.lines()[0].depth == 7)
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn changed_waits_without_a_tokio_runtime_context() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    let waker = futures_util::task::noop_waker();
    let mut context = Context::from_waker(&waker);
    let mut changed = Box::pin(analysis.changed());
    assert!(matches!(changed.as_mut().poll(&mut context), Poll::Pending));
    analysis.navigate(path_at(other_position()));
    let mut ready = false;
    for _ in 0..400 {
        if matches!(changed.as_mut().poll(&mut context), Poll::Ready(())) {
            ready = true;
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(ready);
    let mut next = Box::pin(analysis.changed());
    assert!(matches!(next.as_mut().poll(&mut context), Poll::Pending));
    analysis.navigate(path_at(start_position()));
    let mut second_ready = false;
    for _ in 0..400 {
        if matches!(next.as_mut().poll(&mut context), Poll::Ready(())) {
            second_ready = true;
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(second_ready);
}

#[tokio::test(start_paused = true)]
async fn public_api_rejects_unknown_engines_and_duplicate_ids() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    let unknown = Err(AnalyseError::UnknownEngine(id("missing")));
    assert_eq!(analysis.set_engine_enabled(&id("missing"), true), unknown);
    assert_eq!(analysis.toggle_engine(&id("missing")), unknown);
    assert_eq!(
        analysis.set_settings(&id("missing"), SearchSettings::default()),
        unknown
    );
    let duplicate = Analysis::new(
        launcher(&state),
        &Handle::current(),
        path_at(start_position()),
        vec![config("a"), config("a")],
    )
    .err();
    assert_eq!(duplicate, Some(AnalyseError::DuplicateEngine(id("a"))));
    analysis.toggle_all();
    wait_snapshot(&analysis, |snapshot| {
        snapshot.engines.iter().all(|engine| engine.enabled)
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn configurations_serialize_and_plain_value_types_behave() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    let settings = SearchSettings {
        lines: MultiPv::new(2).unwrap(),
        limit: SearchLimit::Nodes(1_234),
        options: vec![
            combo("Style", "Solid"),
            check("OwnBook", true),
            text("Path", "/tablebase"),
        ],
    };
    analysis.set_settings(&id("a"), settings.clone()).unwrap();
    wait_engine_settings(&analysis, "a", &settings).await;
    let configurations = analysis.configurations();
    assert_eq!(configurations.len(), 2);
    assert_eq!(configurations[0].settings, settings);
    assert_eq!(configurations[1].settings, SearchSettings::default());
    let json = serde_json::to_string(&configurations).unwrap();
    let restored: Vec<EngineConfig> = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, configurations);
    assert_eq!(MultiPv::new(0), None);
    assert_eq!(MultiPv::new(3).unwrap().get(), 3);
    assert_eq!(id("x").as_str(), "x");
    assert_eq!(id("x").to_string(), "x");
    assert_eq!(
        EngineBinary::new("/x"),
        EngineBinary {
            path: PathBuf::from("/x"),
            arguments: Vec::new()
        }
    );
    assert_eq!(
        SearchSettings::default(),
        SearchSettings {
            lines: MultiPv::new(1).unwrap(),
            limit: SearchLimit::Infinite,
            options: Vec::new()
        }
    );
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn pick(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next() as usize) % bound
        }
    }
}

fn random_name(rng: &mut Rng) -> &'static str {
    if rng.pick(2) == 0 { "a" } else { "b" }
}

fn random_settings(rng: &mut Rng) -> SearchSettings {
    let lines = MultiPv::new(if rng.pick(2) == 0 { 1 } else { 2 }).unwrap();
    let limit = match rng.pick(4) {
        0 => SearchLimit::Infinite,
        1 => SearchLimit::Depth(6),
        2 => SearchLimit::MoveTime(Duration::from_millis(50)),
        _ => SearchLimit::Nodes(500),
    };
    let options = if rng.pick(2) == 0 {
        vec![spin("Threads", 2)]
    } else {
        Vec::new()
    };
    SearchSettings {
        lines,
        limit,
        options,
    }
}

fn random_emit(rng: &mut Rng, state: &FakeState) {
    let names = state.active_names();
    if names.is_empty() {
        return;
    }
    let name = names[rng.pick(names.len())].clone();
    let Some(request) = state.active_request(&name) else {
        return;
    };
    let moves = request.position.legal_moves();
    if moves.is_empty() {
        return;
    }
    let Some(mv) = moves.get(rng.pick(moves.len())).copied() else {
        return;
    };
    let max_rank = request.multipv.get();
    let rank = (rng.next() % u64::from(max_rank) + 1) as u16;
    let depth = (rng.next() % 20 + 1) as u32;
    let cp = (rng.next() % 400) as i32 - 200;
    state.emit(&name, vec![search_line(rank, depth, cp, vec![mv])]);
}

fn random_activity(rng: &mut Rng, state: &FakeState) {
    let names = state.active_names();
    if names.is_empty() {
        return;
    }
    let name = names[rng.pick(names.len())].clone();
    if rng.pick(3) == 0 {
        let error = if rng.pick(2) == 0 {
            EngineError::Silent
        } else {
            EngineError::Crashed {
                stderr: Vec::new(),
                stdout: Vec::new(),
            }
        };
        state.fail(&name, error);
    } else {
        state.finish(&name);
    }
}

async fn random_advance(rng: &mut Rng) {
    let ms = match rng.pick(4) {
        0 => 0,
        1 => 50,
        2 => 100,
        _ => 200,
    };
    if ms == 0 {
        settle().await;
    } else {
        advance(ms).await;
    }
}

async fn random_action(rng: &mut Rng, analysis: &Analysis, state: &FakeState, positions: &[Chess]) {
    match rng.pick(8) {
        0 => {
            let position = positions[rng.pick(positions.len())].clone();
            analysis.navigate(path_at(position));
        }
        1 => {
            let name = random_name(rng);
            drop(analysis.toggle_engine(&id(name)));
        }
        2 => {
            let name = random_name(rng);
            drop(analysis.set_settings(&id(name), random_settings(rng)));
        }
        3 => random_emit(rng, state),
        4 => random_activity(rng, state),
        5 => analysis.set_permission(rng.pick(2) == 0),
        6 => random_advance(rng).await,
        _ => settle().await,
    }
}

fn assert_legal_pv(position: &Chess, line: &SearchLine) {
    let mut current = position.clone();
    for mv in &line.pv {
        current = current.play(*mv).unwrap();
    }
}

fn assert_ready_lines(engine: &super::EngineAnalysis, lines: &[SearchLine], position: &Chess) {
    assert!(!lines.is_empty());
    let mut previous = 0;
    for line in lines {
        assert!(line.multipv.get() > previous);
        previous = line.multipv.get();
        assert!(line.multipv.get() <= engine.settings.lines.get());
        assert_legal_pv(position, line);
    }
}

fn assert_engine_inactive_is_off(snapshot: &AnalysisSnapshot, engine: &super::EngineAnalysis) {
    if !engine.enabled || !snapshot.allowed {
        assert_eq!(engine.status, EngineStatus::Off);
    }
}

fn assert_lines_invariant(snapshot: &AnalysisSnapshot, engine: &super::EngineAnalysis) {
    match &engine.lines {
        ShownLines::NoLegalMoves { position } => {
            assert_eq!(position, &snapshot.position);
            assert!(position.legal_moves().is_empty());
        }
        ShownLines::Ready { position, lines } => {
            assert_eq!(position, &snapshot.position);
            assert_ready_lines(engine, lines, position);
        }
        ShownLines::Waiting { position } => {
            assert_eq!(position, &snapshot.position);
            assert!(!position.legal_moves().is_empty());
        }
        ShownLines::Empty { position } => assert_eq!(position, &snapshot.position),
    }
}

fn assert_engine_invariant(snapshot: &AnalysisSnapshot, engine: &super::EngineAnalysis) {
    assert_eq!(engine.lines.position(), &snapshot.position);
    assert_engine_inactive_is_off(snapshot, engine);
    assert_lines_invariant(snapshot, engine);
}

fn assert_snapshot_invariant(snapshot: &AnalysisSnapshot) {
    for engine in &snapshot.engines {
        assert_engine_invariant(snapshot, engine);
    }
}

#[tokio::test(start_paused = true)]
async fn random_interleavings_keep_lines_legal_in_the_shown_position() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a"), config("b")], start_position());
    let positions = vec![
        start_position(),
        other_position(),
        third_position(),
        mate_position(),
        stalemate_position(),
    ];
    let mut rng = Rng(0x1234_5678_9abc_def0);
    for _ in 0..120 {
        random_action(&mut rng, &analysis, &state, &positions).await;
        settle().await;
        assert_snapshot_invariant(&analysis.snapshot());
    }
    drop(analysis);
    advance(2000).await;
    wait_for(&state, |state| state.active_names().is_empty()).await;
    wait_for(&state, |state| {
        let inner = state.lock();
        inner.dropped.len() == inner.launches.len()
    })
    .await;
}

#[test]
fn actor_control_ignores_stale_cancel_finish_and_begin_calls() {
    let control = super::send_commands::ActorControl::new();
    assert!(!control.begin(SearchToken(1), Cancel::new()));
    control.set_desired(SearchToken(1));
    assert!(control.is_desired(SearchToken(1)));
    assert!(!control.begin(SearchToken(2), Cancel::new()));
    let cancel = Cancel::new();
    assert!(control.begin(SearchToken(1), cancel.clone()));
    control.cancel(SearchToken(2));
    control.finish(SearchToken(2));
    assert!(control.is_desired(SearchToken(1)));
    assert!(!cancel.is_cancelled());
    control.cancel(SearchToken(1));
    assert!(!control.is_desired(SearchToken(1)));
    assert!(cancel.is_cancelled());
    control.finish(SearchToken(1));
    control.finish(SearchToken(1));
}

#[test]
fn unknown_engine_commands_and_events_are_ignored() {
    let mut decision = decision_with(&["a"]);
    for event in [
        Event::Command(Command::SetEnabled {
            engine: id("missing"),
            enabled: true,
        }),
        Event::Command(Command::SetEnabled {
            engine: id("missing"),
            enabled: false,
        }),
        Event::Command(Command::SetSettings {
            engine: id("missing"),
            settings: SearchSettings::default(),
        }),
        Event::SearchStarted(EngineSearch {
            engine: id("missing"),
            token: SearchToken(1),
        }),
        Event::SearchEnded(EngineSearch {
            engine: id("missing"),
            token: SearchToken(1),
        }),
        Event::SearchFailed {
            engine: id("missing"),
            error: EngineError::Silent,
        },
    ] {
        assert!(!decision.apply(Duration::ZERO, event).changed);
    }
    let mut effects = Vec::new();
    decision.reload_engine(&id("missing"), Duration::ZERO, &mut effects);
    assert!(effects.is_empty());
}

#[test]
fn search_end_without_an_active_search_is_ignored() {
    let mut decision = decision_with(&["a"]);
    let out = decision.apply(
        Duration::ZERO,
        Event::SearchEnded(EngineSearch {
            engine: id("a"),
            token: SearchToken(1),
        }),
    );
    assert!(!out.changed);
}

#[test]
fn mate_scores_flow_through_eval_lines_and_empty_arrow_lists_are_skipped() {
    let winning = search_line(1, 1, 0, Vec::new());
    let mut winning = winning;
    winning.score = Score::Mate(2);
    let losing = SearchLine {
        score: Score::Mate(-3),
        ..winning.clone()
    };
    assert!((EvalLine::from_search_line(&winning).win_chance - 97.544_743_634).abs() < 0.0001);
    assert!((EvalLine::from_search_line(&losing).win_chance - 2.455_256_366).abs() < 0.0001);
    let zero_mate = SearchLine {
        score: Score::Mate(0),
        ..winning
    };
    assert!((EvalLine::from_search_line(&zero_mate).win_chance - 50.0).abs() < 0.0001);
    let empty = BTreeMap::from([(0_usize, Vec::new())]);
    assert!(build_eval_arrows(&empty, false).is_empty());
}

#[tokio::test(start_paused = true)]
async fn typed_settings_options_reach_the_engine_configure_call() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    let settings = SearchSettings {
        lines: MultiPv::new(1).unwrap(),
        limit: SearchLimit::Infinite,
        options: vec![
            check("OwnBook", true),
            combo("Style", "Solid"),
            text("Path", "/tablebase"),
        ],
    };
    analysis.set_settings(&id("a"), settings.clone()).unwrap();
    wait_engine_settings(&analysis, "a", &settings).await;
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_for(&state, |state| {
        state.active_names().iter().any(|name| name == "a")
    })
    .await;
    let configured = state.lock().configures.iter().any(|(path, options)| {
        has_engine_name(path, "a")
            && options.contains(&OptionValue::Check {
                name: "OwnBook".into(),
                value: true,
            })
            && options.contains(&OptionValue::Combo {
                name: "Style".into(),
                value: "Solid".into(),
            })
            && options.contains(&OptionValue::String {
                name: "Path".into(),
                value: "/tablebase".into(),
            })
    });
    assert!(configured);
}

#[test]
fn arrow_cutoff_and_relative_loss_are_exact() {
    let engines = BTreeMap::from([(
        0,
        vec![
            eval_line(&[("e2", "e4")], 20.0),
            eval_line(&[("d2", "d4")], 17.5),
            eval_line(&[("c2", "c4")], 15.0),
        ],
    )]);
    let arrows: Vec<EvalArrow> = build_eval_arrows(&engines, false);
    assert_eq!(arrows.len(), 3);
    assert_eq!(arrows[1].win_chance_loss, 2.5);
    assert_eq!(arrows[2].win_chance_loss, 5.0);
    assert!(!super::build_arrows::within_arrow_cutoff(20.0, 10.0));
    assert!(super::build_arrows::within_arrow_cutoff(20.0, 10.001));
    assert!(!super::build_arrows::within_arrow_cutoff(20.0, 9.999));
}

#[test]
fn position_path_validates_moves_and_tracks_repetition_history() {
    let start = start_position();
    let empty = path_at(start.clone());
    let looped = path_with(&start, &["g1f3", "g8f6", "f3g1", "f6g8"]);
    assert_eq!(looped.position(), empty.position());
    assert_eq!(looped.history().len(), 4);
    assert!(empty.history().is_empty());
    let other = other_position();
    let other_path = path_at(other.clone());
    assert_eq!(other_path.start(), &other);
    assert!(empty.moves().is_empty());
    let duplicate = PositionPath::new(start.clone(), vec![uci_move(&other_position(), "a1a2")]);
    assert_eq!(duplicate, Err(AnalyseError::IllegalMove));
    let reset = path_with(
        &start,
        &["g1f3", "g8f6", "f3g1", "f6g8", "e2e4", "e7e5", "d2d4"],
    );
    let direct = path_with(&start, &["e2e4", "e7e5", "d2d4"]);
    assert_eq!(reset.position(), direct.position());
    assert!(reset.history().is_empty());
}

#[tokio::test(start_paused = true)]
async fn engine_request_carries_the_game_moves_and_cache_distinguishes_history() {
    let state = Arc::new(FakeState::default());
    let start = start_position();
    let direct = path_with(&start, &["e2e4", "e7e5", "g1f3"]);
    let looped = path_with(
        &start,
        &["e2e4", "e7e5", "g1f3", "g8f6", "f3g1", "f6g8", "g1f3"],
    );
    let reordered = path_with(
        &start,
        &["g1f3", "g8f6", "f3g1", "f6g8", "e2e4", "e7e5", "g1f3"],
    );
    let analysis = analysis_with_path(&state, vec![config("a")], direct.clone());
    start_engine(&analysis, &state, "a").await;
    {
        let request = state.active_request("a").unwrap();
        assert_eq!(request.position, start);
        assert_eq!(request.moves, direct.moves());
    }
    finish_with_line(&analysis, &state, &direct, (5, 20, "b8c6")).await;
    assert_eq!(looped.position(), direct.position());
    assert_eq!(reordered.position(), direct.position());
    analysis.navigate(looped.clone());
    wait_snapshot(&analysis, |snapshot| {
        snapshot.position == *direct.position()
            && snapshot
                .engine(&id("a"))
                .is_some_and(|engine| engine.lines.lines().is_empty())
    })
    .await;
    advance(100).await;
    wait_request(&state, "a", |request| request.moves == looped.moves()).await;
    finish_with_line(&analysis, &state, &looped, (6, 10, "b8c6")).await;
    let searches = state.lock().searches.len();
    analysis.navigate(reordered.clone());
    wait_snapshot(&analysis, |snapshot| {
        snapshot.engine(&id("a")).is_some_and(|engine| {
            engine
                .lines
                .lines()
                .first()
                .is_some_and(|line| line.depth == 5)
        })
    })
    .await;
    advance(200).await;
    assert_eq!(state.lock().searches.len(), searches);
    assert_eq!(state.lock().launches.len(), 1);
}

async fn finish_with_line(
    analysis: &Analysis,
    state: &FakeState,
    path: &PositionPath,
    line: (u32, i32, &str),
) {
    let (depth, cp, token) = line;
    state.emit(
        "a",
        vec![line_in(path.position(), (1, depth, cp), &[token])],
    );
    wait_engine_depth(analysis, "a", depth).await;
    state.finish("a");
    wait_engine_status(analysis, "a", EngineStatus::Finished).await;
}

#[tokio::test(start_paused = true)]
async fn five_hundred_position_changes_in_a_second_start_one_search_on_one_process() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    for index in 0..500_u32 {
        let position = if index % 2 == 0 {
            other_position()
        } else {
            third_position()
        };
        analysis.navigate(path_at(position.clone()));
        wait_snapshot(&analysis, |snapshot| snapshot.position == position).await;
        advance(2).await;
    }
    assert!(state.active_names().is_empty());
    assert!(state.lock().searches.is_empty());
    advance(100).await;
    wait_for(&state, |state| state.active_names().len() == 1).await;
    assert_eq!(state.lock().searches.len(), 1);
    assert_eq!(state.lock().launches.len(), 1);
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn crashing_at_every_start_never_loops_and_retries_only_when_asked() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            launch_fault: Some(FakeFault::Crashed),
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_engine_status(
        &analysis,
        "a",
        EngineStatus::Failed(EngineError::Crashed {
            stderr: vec!["err".into()],
            stdout: vec!["out".into()],
        }),
    )
    .await;
    for attempt in 2..=5 {
        analysis.set_engine_enabled(&id("a"), true).unwrap();
        wait_engine_status(&analysis, "a", EngineStatus::Starting).await;
        advance(100).await;
        wait_for(&state, |state| state.lock().launches.len() == attempt).await;
        wait_snapshot(&analysis, |snapshot| {
            snapshot
                .engine(&id("a"))
                .is_some_and(|engine| matches!(engine.status, EngineStatus::Failed(_)))
        })
        .await;
    }
    advance(500).await;
    assert_eq!(state.lock().launches.len(), 5);
    assert!(state.lock().searches.is_empty());
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn engine_removed_from_disk_keeps_running_until_a_retry_fails() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    state.emit("a", vec![start_line(1, 5, 10)]);
    wait_engine_depth(&analysis, "a", 5).await;
    state.set_script(
        "a",
        FakeScript {
            launch_fault: Some(FakeFault::NotFound),
            ..FakeScript::default()
        },
    );
    analysis.navigate(path_at(other_position()));
    wait_snapshot(&analysis, |snapshot| snapshot.position == other_position()).await;
    advance(100).await;
    wait_request(&state, "a", |request| request.position == other_position()).await;
    assert_eq!(state.lock().launches.len(), 1);
    assert_eq!(state.lock().created, 1);
    state.fail("a", EngineError::Silent);
    wait_engine_status(&analysis, "a", EngineStatus::Failed(EngineError::Silent)).await;
    wait_dropped(&state, "a").await;
    let log = write_engine_log(&analysis.engine_log(&id("a")));
    assert_eq!(log, format!("< id name {}\n", engine_path("a")));
    assert_eq!(analysis.engine_log(&id("b")), []);
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_engine_status(&analysis, "a", EngineStatus::Starting).await;
    advance(100).await;
    wait_for(&state, |state| state.lock().launches.len() == 2).await;
    wait_engine_status(
        &analysis,
        "a",
        EngineStatus::Failed(EngineError::NotFound(PathBuf::from(engine_path("a")))),
    )
    .await;
    assert!(state.active_names().is_empty());
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn withdrawing_permission_during_launch_cancels_it_and_granting_restarts() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            launch_waits_cancel: true,
            ..FakeScript::default()
        },
    );
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_for(&state, |state| state.lock().launches.len() == 1).await;
    let cancel = state.lock().launch_cancels[0].clone();
    analysis.set_permission(false);
    wait_snapshot(&analysis, |snapshot| {
        !snapshot.allowed
            && snapshot
                .engine(&id("a"))
                .is_some_and(|engine| engine.status == EngineStatus::Off)
    })
    .await;
    assert!(cancel.is_cancelled());
    assert!(state.active_names().is_empty());
    state.set_script("a", FakeScript::default());
    analysis.set_permission(true);
    wait_engine_status(&analysis, "a", EngineStatus::Starting).await;
    advance(100).await;
    wait_for(&state, |state| state.lock().launches.len() == 2).await;
    wait_for(&state, |state| {
        state.active_names().iter().any(|name| name == "a")
    })
    .await;
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn closing_the_tab_during_search_ends_process_and_actor() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    assert_eq!(state.lock().live, 1);
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
    assert_eq!(state.lock().launches.len(), 1);
}

fn step_settings(index: u32) -> SearchSettings {
    SearchSettings {
        lines: MultiPv::new(if index.is_multiple_of(2) { 1 } else { 2 }).unwrap(),
        limit: SearchLimit::Depth(10 + index),
        options: vec![spin("Threads", i64::from(index + 1))],
    }
}

#[tokio::test(start_paused = true)]
async fn fifty_quick_settings_changes_apply_only_the_last_one() {
    let state = Arc::new(FakeState::default());
    let analysis = analysis_with(&state, vec![config("a")], start_position());
    start_engine(&analysis, &state, "a").await;
    for index in 0..50_u32 {
        let settings = step_settings(index);
        analysis.set_settings(&id("a"), settings.clone()).unwrap();
        wait_engine_settings(&analysis, "a", &settings).await;
        advance(1).await;
    }
    let last = step_settings(49);
    advance(100).await;
    wait_request(&state, "a", |request| {
        request.limit == last.limit && request.multipv == last.lines
    })
    .await;
    assert_eq!(state.lock().launches.len(), 1);
    assert_eq!(state.lock().searches.len(), 2);
    let configured = state
        .lock()
        .configures
        .iter()
        .any(|(path, options)| has_engine_name(path, "a") && options == &last.options);
    assert!(configured);
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(&state);
}

#[tokio::test(start_paused = true)]
async fn the_same_engine_in_two_tabs_has_two_independent_processes() {
    let first_state = Arc::new(FakeState::default());
    let second_state = Arc::new(FakeState::default());
    let first = analysis_with(&first_state, vec![config("a")], start_position());
    let second = analysis_with(&second_state, vec![config("a")], start_position());
    start_engine(&first, &first_state, "a").await;
    start_engine(&second, &second_state, "a").await;
    assert_eq!(first_state.lock().live, 1);
    assert_eq!(second_state.lock().live, 1);
    first.toggle_engine(&id("a")).unwrap();
    wait_engine_status(&first, "a", EngineStatus::Off).await;
    wait_dropped(&first_state, "a").await;
    assert_no_live(&first_state);
    assert_eq!(second_state.lock().live, 1);
    assert_eq!(second_state.lock().launches.len(), 1);
    wait_snapshot(&second, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.status == EngineStatus::Running)
    })
    .await;
    let first_shared = Arc::clone(&first.shared);
    let second_shared = Arc::clone(&second.shared);
    drop(first);
    drop(second);
    settle().await;
    wait_no_actors(&first_shared).await;
    wait_no_actors(&second_shared).await;
    assert_no_live(&first_state);
    assert_no_live(&second_state);
}

async fn close_and_assert_clean(analysis: Analysis, state: &FakeState) {
    let shared = Arc::clone(&analysis.shared);
    drop(analysis);
    settle().await;
    wait_no_actors(&shared).await;
    assert_no_live(state);
}

async fn start_with_settings(state: &Arc<FakeState>, settings: SearchSettings) -> Analysis {
    let analysis = analysis_with(
        state,
        vec![config_with_settings("a", settings)],
        start_position(),
    );
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    wait_request(state, "a", |request| request.position == start_position()).await;
    analysis
}

async fn browse_twenty_changes(analysis: &Analysis) -> Chess {
    let mut last = other_position();
    for index in 0..20 {
        last = if index % 2 == 0 {
            other_position()
        } else {
            third_position()
        };
        analysis.navigate(path_at(last.clone()));
        wait_snapshot(analysis, |snapshot| snapshot.position == last).await;
        advance(200).await;
    }
    last
}

#[tokio::test(start_paused = true)]
async fn slow_start_and_configure_survive_fast_browsing() {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            launch_delay: Duration::from_secs(5),
            configure_delay: Duration::from_secs(5),
            description_options: vec![EngineOption::Spin {
                name: "Threads".into(),
                default: 1,
                min: 1,
                max: 64,
            }],
            ..FakeScript::default()
        },
    );
    let settings = SearchSettings {
        options: vec![spin("Threads", 2)],
        ..SearchSettings::default()
    };
    let analysis = analysis_with(
        &state,
        vec![config_with_settings("a", settings)],
        start_position(),
    );
    analysis.set_engine_enabled(&id("a"), true).unwrap();
    wait_snapshot(&analysis, |snapshot| {
        snapshot
            .engine(&id("a"))
            .is_some_and(|engine| engine.enabled)
    })
    .await;
    advance(100).await;
    let last = browse_twenty_changes(&analysis).await;
    assert_eq!(state.lock().launches.len(), 1);
    assert!(state.lock().searches.is_empty());
    assert!(state.lock().configures.is_empty());
    advance(1000).await;
    advance(5000).await;
    wait_request(&state, "a", |request| request.position == last).await;
    assert_eq!(state.lock().launches.len(), 1);
    assert_eq!(state.lock().searches.len(), 1);
    assert_eq!(state.lock().configures.len(), 1);
    close_and_assert_clean(analysis, &state).await;
}

#[tokio::test(start_paused = true)]
async fn equal_settings_configure_the_session_once_across_ten_positions() {
    let state = Arc::new(FakeState::default());
    let settings = SearchSettings {
        options: vec![spin("Threads", 2)],
        ..SearchSettings::default()
    };
    let analysis = start_with_settings(&state, settings).await;
    wait_for(&state, |state| state.lock().configures.len() == 1).await;
    for index in 0..10 {
        let position = if index % 2 == 0 {
            other_position()
        } else {
            third_position()
        };
        analysis.navigate(path_at(position.clone()));
        wait_snapshot(&analysis, |snapshot| snapshot.position == position).await;
        advance(100).await;
        wait_request(&state, "a", |request| request.position == position).await;
    }
    assert_eq!(state.lock().configures.len(), 1);
    assert_eq!(state.lock().launches.len(), 1);
    assert_eq!(state.lock().searches.len(), 11);
    close_and_assert_clean(analysis, &state).await;
}

fn engine_defaults() -> Vec<EngineOption> {
    vec![
        EngineOption::Spin {
            name: "Threads".into(),
            default: 1,
            min: 1,
            max: 64,
        },
        EngineOption::Spin {
            name: "Hash".into(),
            default: 16,
            min: 1,
            max: 1024,
        },
        EngineOption::Combo {
            name: "Style".into(),
            default: "Solid".into(),
            choices: vec!["Solid".into(), "Active".into()],
        },
    ]
}

fn engine_with_defaults() -> Arc<FakeState> {
    let state = Arc::new(FakeState::default());
    state.set_script(
        "a",
        FakeScript {
            description_options: engine_defaults(),
            ..FakeScript::default()
        },
    );
    state
}

#[tokio::test(start_paused = true)]
async fn removed_option_resets_to_the_engine_default() {
    let state = engine_with_defaults();
    let initial = SearchSettings {
        options: vec![spin("Threads", 2), spin("Hash", 64)],
        ..SearchSettings::default()
    };
    let analysis = start_with_settings(&state, initial).await;
    let reduced = SearchSettings {
        options: vec![spin("Threads", 2)],
        ..SearchSettings::default()
    };
    analysis.set_settings(&id("a"), reduced.clone()).unwrap();
    wait_engine_settings(&analysis, "a", &reduced).await;
    advance(100).await;
    wait_for(&state, |state| state.lock().configures.len() == 2).await;
    assert_eq!(state.lock().configures[0].1.len(), 2);
    assert_eq!(state.lock().configures[1].1, vec![spin("Hash", 16)]);
    close_and_assert_clean(analysis, &state).await;
}

#[tokio::test(start_paused = true)]
async fn changed_options_send_only_differences_and_removing_all_resets_changed_ones() {
    let state = engine_with_defaults();
    let initial = SearchSettings {
        options: vec![spin("Threads", 2), spin("Hash", 64)],
        ..SearchSettings::default()
    };
    let analysis = start_with_settings(&state, initial).await;
    let changed = SearchSettings {
        options: vec![spin("Threads", 5), combo("Style", "Solid")],
        ..SearchSettings::default()
    };
    analysis.set_settings(&id("a"), changed.clone()).unwrap();
    wait_engine_settings(&analysis, "a", &changed).await;
    advance(100).await;
    wait_for(&state, |state| state.lock().configures.len() == 2).await;
    let second = state.lock().configures[1].1.clone();
    assert!(second.contains(&spin("Threads", 5)));
    assert!(second.contains(&combo("Style", "Solid")));
    assert!(second.contains(&spin("Hash", 16)));
    let removed = SearchSettings::default();
    analysis.set_settings(&id("a"), removed.clone()).unwrap();
    wait_engine_settings(&analysis, "a", &removed).await;
    advance(100).await;
    wait_for(&state, |state| state.lock().configures.len() == 3).await;
    let third = state.lock().configures[2].1.clone();
    assert_eq!(third, vec![spin("Threads", 1)]);
    close_and_assert_clean(analysis, &state).await;
}

fn option_description() -> EngineDescription {
    EngineDescription {
        name: "test".into(),
        author: "test".into(),
        options: vec![
            EngineOption::Check {
                name: "Check".into(),
                default: false,
            },
            EngineOption::Spin {
                name: "Spin".into(),
                default: 1,
                min: 1,
                max: 10,
            },
            EngineOption::Combo {
                name: "Combo".into(),
                default: "Solid".into(),
                choices: vec!["Solid".into(), "Active".into()],
            },
            EngineOption::String {
                name: "String".into(),
                default: "base".into(),
            },
            EngineOption::Button {
                name: "Button".into(),
            },
        ],
    }
}

fn option_wanted() -> Vec<OptionValue> {
    vec![
        OptionValue::Check {
            name: "Check".into(),
            value: true,
        },
        OptionValue::Spin {
            name: "Spin".into(),
            value: 2,
        },
        OptionValue::Spin {
            name: "Spin".into(),
            value: 4,
        },
        OptionValue::Combo {
            name: "Combo".into(),
            value: "Active".into(),
        },
        OptionValue::String {
            name: "String".into(),
            value: "set".into(),
        },
        OptionValue::Button {
            name: "Button".into(),
        },
        OptionValue::Spin {
            name: "Unknown".into(),
            value: 3,
        },
    ]
}

#[test]
fn option_plan_sends_each_option_once_with_the_last_duplicate() {
    let description = option_description();
    let mut sent = super::apply_options::SentOptions::default();
    let plan = sent.plan(&description, &option_wanted());
    assert_eq!(plan.commands.len(), 6);
    assert!(!plan.commands.contains(&spin("Spin", 2)));
    assert!(plan.commands.contains(&spin("Spin", 4)));
    sent.commit(plan);
    assert!(
        sent.plan(&description, &option_wanted())
            .commands
            .is_empty()
    );
}

#[test]
fn option_plan_resets_defaults_and_forgets_unknown_options() {
    let description = option_description();
    let mut sent = super::apply_options::SentOptions::default();
    let plan = sent.plan(&description, &option_wanted());
    sent.commit(plan);
    let reset = sent.plan(&description, &[]);
    assert_eq!(
        reset.commands,
        vec![
            OptionValue::Check {
                name: "Check".into(),
                value: false
            },
            combo("Combo", "Solid"),
            spin("Spin", 1),
            text("String", "base"),
        ]
    );
    sent.commit(reset);
    assert!(sent.plan(&description, &[]).commands.is_empty());
    let readded = sent.plan(
        &description,
        &[
            OptionValue::Button {
                name: "Button".into(),
            },
            spin("Unknown", 5),
        ],
    );
    assert_eq!(readded.commands.len(), 2);
}
