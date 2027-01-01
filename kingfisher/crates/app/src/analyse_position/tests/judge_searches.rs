//! Which search runs, and which of its lines are shown.

use super::*;

fn decision_with(ids: &[&str]) -> Decision {
    Decision::new(
        path_at(start_position()),
        ids.iter().map(|name| config(name)).collect(),
    )
}

fn other_line(rank: u16, depth: u32, cp: i32) -> SearchLine {
    line_in(&other_position(), (rank, depth, cp), &["a1a2"])
}

fn command(
    decision: &mut Decision,
    at: u64,
    command: Command,
) -> super::super::judge_searches::Outcome {
    decision.apply(Duration::from_millis(at), Event::Command(command))
}

fn lines_event(name: &str, token: SearchToken, lines: Vec<SearchLine>) -> Event {
    Event::Lines(LineReport {
        engine: id(name),
        token,
        lines,
    })
}

fn effect_closes(out: &super::super::judge_searches::Outcome, name: &str) -> bool {
    out.effects
        .iter()
        .any(|effect| matches!(effect, Effect::CloseActor { engine } if *engine == id(name)))
}

fn start_effect(effect: &Effect) -> &super::super::send_commands::StartSearchEffect {
    match effect {
        Effect::StartSearch(start) => start,
        _ => panic!("expected a start effect"),
    }
}

fn only_start(
    out: &super::super::judge_searches::Outcome,
) -> &super::super::send_commands::StartSearchEffect {
    let starts: Vec<_> = out
        .effects
        .iter()
        .filter(|effect| matches!(effect, Effect::StartSearch(_)))
        .collect();
    assert_eq!(starts.len(), 1);
    start_effect(starts[0])
}

fn started_token(out: &super::super::judge_searches::Outcome) -> SearchToken {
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

// --- pure state machine tests ---------------------------------------------

#[test]
fn engines_start_off_with_no_lines_and_permission() {
    let decision = decision_with(&["a"]);
    let initial = decision.snapshot();
    assert_eq!(initial.position, start_position());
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
}

fn enable_command(
    decision: &mut Decision,
    at: u64,
    name: &str,
    enabled: bool,
) -> super::super::judge_searches::Outcome {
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
fn a_failed_engine_stays_failed_across_navigation_until_retried() {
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
