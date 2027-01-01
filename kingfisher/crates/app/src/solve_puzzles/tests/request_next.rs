//! Which puzzle comes next, and what happens when none is left.

use super::*;

fn corpus(count: u16, rating_base: u16) -> Vec<(Puzzle, Vec<String>)> {
    (0..count)
        .map(|index| {
            (
                standard(
                    &format!("p{index}"),
                    "e2e4 e7e5",
                    rating_base.saturating_add(index),
                ),
                Vec::new(),
            )
        })
        .collect()
}

#[test]
fn progressive_alternating_over_two_hundred_puzzles_neither_repeats_nor_ends_early() {
    let mut items = corpus(200, 1200);
    for (index, (puzzle, _)) in items.iter_mut().enumerate() {
        puzzle.moves = if index % 2 == 0 {
            "e2e4 e7e5".to_owned()
        } else {
            "d2d4 d7d5".to_owned()
        };
    }
    let (mut flow, db, sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    settings.range = RatingRange {
        min: Rating::new(1000),
        max: Rating::new(1500),
    };
    flow.set_settings(settings, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/progressive.duckdb", 42).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let mut steps = 0_usize;
    while let Some(current) = fetch_next(&mut flow, Duration::ZERO).unwrap() {
        assert!(seen.insert(current.id.clone()), "repeated {:?}", current.id);
        steps += 1;
        assert!(steps <= 200, "too many puzzles");
        if current
            .id
            .as_str()
            .ends_with(|ch: char| ch.is_ascii_digit())
        {
            // Alternate right and wrong while progressive mode moves the range.
            let digit: u32 = current.id.as_str()[1..].parse().unwrap();
            let reply = if digit.is_multiple_of(2) {
                "e7e5"
            } else {
                "e7e6"
            };
            flow.submit_move(reply, Duration::ZERO).unwrap();
        }
        assert!(steps <= 200);
        if seen.len() == 200 {
            break;
        }
        assert!(
            flow.session().unwrap().filter().range.is_valid(),
            "range must stay valid"
        );
    }
    assert_eq!(steps, 200);
    assert!(fetch_next(&mut flow, Duration::ZERO).unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    let queries = db.queries();
    assert!(queries.len() > 200);
    let _ = sessions;
}

#[test]
fn progressive_table_raises_lowers_keeps_with_help_and_widens_empty_ranges() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1500), vec!["rare".into()]),
        (standard("p2", "d2d4 d7d5", 1500), vec!["rare".into()]),
        (standard("p3", "c2c4 c7c5", 1200), vec!["rare".into()]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    settings.range = RatingRange {
        min: Rating::new(1000),
        max: Rating::new(2000),
    };
    settings.themes = vec!["rare".into()];
    flow.set_settings(settings, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/table.duckdb", 1).unwrap();
    let first = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(first.rating.value(), 1500);
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    // Solved at 1500 -> 1550..1600 has no puzzle; widen step by step to 1500..1650.
    let second = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(second.rating.value(), 1500);
    assert_eq!(flow.settings().range.min.value(), 1500);
    assert_eq!(flow.settings().range.max.value(), 1650);
    flow.submit_move("d7d6", Duration::ZERO).unwrap();
    // Failed at 1500 -> 1400..1450 has no puzzle; widen until 1200 is included.
    let third = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(third.rating.value(), 1200);
    assert_eq!(flow.settings().range.min.value(), 1200);
    assert_eq!(flow.settings().range.max.value(), 1650);
    let _ = sessions;
}

#[test]
fn progressive_widens_at_the_top_and_bottom_and_ends_when_nothing_matches() {
    let items = vec![
        (standard("top", "e2e4 e7e5", 3990), vec![]),
        (standard("top2", "d2d4 d7d5", 3990), vec![]),
        (standard("low", "c2c4 c7c5", 20), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    settings.range = RatingRange {
        min: Rating::new(3900),
        max: Rating::new(4000),
    };
    flow.set_settings(settings, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/bounds.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    // Solved at 3990 -> 4000..4000; widen to 3950..4000 and find top2.
    let second = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(second.id, PuzzleId::new("top2"));

    let (mut low_flow, _db2, _sessions2) = setup(vec![
        (standard("a", "e2e4 e7e5", 20), vec![]),
        (standard("b", "d2d4 d7d5", 20), vec![]),
    ]);
    let mut low = PuzzleSettings::default();
    low.progressive = true;
    low.range = RatingRange {
        min: Rating::new(0),
        max: Rating::new(100),
    };
    low_flow.set_settings(low, Duration::ZERO).unwrap();
    open_flow(&mut low_flow, "/tmp/low.duckdb", 2).unwrap();
    let _ = fetch_next(&mut low_flow, Duration::ZERO).unwrap();
    low_flow.submit_move("e7e6", Duration::ZERO).unwrap();
    let next = fetch_next(&mut low_flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(next.id, PuzzleId::new("b"));

    let (mut none_flow, _db3, _sessions3) = setup(vec![(
        standard("x", "e2e4 e7e5", 1200),
        vec!["rare".into()],
    )]);
    let mut none = PuzzleSettings::default();
    none.progressive = true;
    none.range = RatingRange {
        min: Rating::new(1000),
        max: Rating::new(1500),
    };
    none.themes = vec!["missing".into()];
    none_flow.set_settings(none, Duration::ZERO).unwrap();
    open_flow(&mut none_flow, "/tmp/none.duckdb", 3).unwrap();
    assert!(
        fetch_next(&mut none_flow, Duration::ZERO)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        none_flow.state(),
        Some(&PuzzleState::Ended(EndReason::NoMatchingPuzzles))
    );
}

#[test]
fn filter_changes_skip_answered_puzzles_until_explicitly_started_over() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec!["mate".into()]),
        (standard("p2", "d2d4 d7d5", 1900), vec!["endgame".into()]),
    ];
    let (mut flow, db, sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.range = RatingRange {
        min: Rating::new(1000),
        max: Rating::new(2000),
    };
    flow.set_settings(settings.clone(), Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/filter.duckdb", 7).unwrap();
    let first = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(first.id, PuzzleId::new("p1"));
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    let second = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(second.id, PuzzleId::new("p2"));
    flow.submit_move("d7d6", Duration::ZERO).unwrap();

    // Both answered; changing the filter and back must not repeat either.
    let narrow = PuzzleFilter::new(RatingRange {
        min: Rating::new(1800),
        max: Rating::new(2000),
    });
    flow.apply_filter(narrow, Duration::from_millis(1)).unwrap();
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::FilterChanged))
    );
    assert!(fetch_next(&mut flow, Duration::ZERO).unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    flow.apply_filter(settings.filter(), Duration::from_millis(2))
        .unwrap();
    assert!(fetch_next(&mut flow, Duration::ZERO).unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Solved)
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Failed)
    );

    // Starting over explicitly clears results and allows the same puzzles again.
    flow.start_over(99, Duration::from_millis(3)).unwrap();
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::NotStarted))
    );
    assert!(flow.outcome_for(&PuzzleId::new("p1")).is_none());
    let again = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(again.id, PuzzleId::new("p1"));
    assert_eq!(flow.session().unwrap().seed(), 99);
    assert!(flow.session_save_deadline().is_some());
    let queries = db.queries();
    assert!(queries.last().unwrap().2 <= 1);
    let _ = sessions;
}

#[test]
fn damaged_puzzle_and_job_errors_report_once_and_keep_state() {
    let items = vec![(puzzle("bad", START_FEN, "e2e4 e7e4", 1200), vec![])];
    let (mut flow, db, _sessions) = setup(items);
    open_flow(&mut flow, "/tmp/bad.duckdb", 1).unwrap();
    assert_eq!(fetch_next(&mut flow, Duration::ZERO), Ok(None));
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    assert_eq!(
        flow.notice(),
        Some(&SessionNotice::DamagedPuzzles { count: 1 })
    );
    assert_eq!(
        flow.take_notice(),
        Some(SessionNotice::DamagedPuzzles { count: 1 })
    );
    assert!(flow.notice().is_none());
    db.set_next_error(Some(SolvePuzzlesError::DatabaseFailed("boom".into())));
    assert_eq!(
        fetch_next(&mut flow, Duration::ZERO),
        Err(SolvePuzzlesError::DatabaseFailed("boom".into()))
    );
    db.set_next_error(None);
    // Cancelling a next job returns Cancelled and keeps the old state.
    let cancel = Cancel::new();
    cancel.cancel();
    let request = flow.request_next().unwrap();
    let result = request.run(&cancel);
    assert_eq!(
        flow.apply_next_result(result, Duration::ZERO),
        Err(SolvePuzzlesError::Cancelled)
    );
}

#[test]
fn next_requests_do_no_io_until_run_and_stale_results_are_dropped() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
    ];
    let (mut flow, db, _sessions) = setup(items);
    open_flow(&mut flow, "/tmp/stale-next.duckdb", 1).unwrap();
    let first = flow.request_next().unwrap();
    assert!(db.queries().is_empty());
    let second = flow.request_next().unwrap();
    let first_result = first.run(&Cancel::new());
    assert_eq!(
        flow.apply_next_result(first_result, Duration::ZERO)
            .unwrap(),
        NextPuzzleApplication::Stale
    );
    assert!(flow.current().is_none());
    let second_result = second.run(&Cancel::new());
    assert_eq!(
        flow.apply_next_result(second_result, Duration::ZERO)
            .unwrap(),
        NextPuzzleApplication::Started
    );
    assert!(flow.current().is_some());
    let old = flow.request_next().unwrap();
    flow.apply_filter(
        PuzzleFilter::new(RatingRange {
            min: Rating::new(1000),
            max: Rating::new(2000),
        }),
        Duration::ZERO,
    )
    .unwrap();
    let old_result = old.run(&Cancel::new());
    let applied = flow.apply_next_result(old_result, Duration::ZERO).unwrap();
    assert_eq!(applied, NextPuzzleApplication::StaleFilterChanged);
}

#[test]
fn damaged_puzzles_are_skipped_counted_and_reported_once() {
    let items = vec![
        (puzzle("bad-line", START_FEN, "e2e4 e7e4", 1200), vec![]),
        (puzzle("bad-fen", "not a fen", "e2e4 e7e5", 1200), vec![]),
        (standard("good", "e2e4 e7e5", 1200), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    open_flow(&mut flow, "/tmp/damaged.duckdb", 1).unwrap();
    let next = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(next.id, PuzzleId::new("good"));
    assert_eq!(
        flow.notice(),
        Some(&SessionNotice::DamagedPuzzles { count: 2 })
    );
    assert_eq!(
        flow.take_notice(),
        Some(SessionNotice::DamagedPuzzles { count: 2 })
    );
    assert!(flow.notice().is_none());
    assert!(fetch_next(&mut flow, Duration::ZERO).unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    assert!(flow.notice().is_none());
}

#[test]
fn progressive_widens_after_solved_with_help_and_unchanged_ranges() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1500), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    settings.range = RatingRange {
        min: Rating::new(1400),
        max: Rating::new(1600),
    };
    flow.set_settings(settings, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/help-widen.duckdb", 1).unwrap();
    let first = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(first.id, PuzzleId::new("p1"));
    flow.hint(Duration::ZERO).unwrap();
    flow.hint(Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("e7e5", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::SolvedWithHelp)
    );
    let second = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(second.id, PuzzleId::new("p2"));
    assert!(flow.settings().range.min <= Rating::new(1200));

    let (mut unchanged, _db2, _sessions2) = setup(vec![
        (standard("low", "e2e4 e7e5", 0), vec![]),
        (standard("higher", "d2d4 d7d5", 100), vec![]),
    ]);
    let mut zero = PuzzleSettings::default();
    zero.progressive = true;
    zero.range = RatingRange {
        min: Rating::new(0),
        max: Rating::new(0),
    };
    unchanged.set_settings(zero, Duration::ZERO).unwrap();
    open_flow(&mut unchanged, "/tmp/unchanged-range.duckdb", 2).unwrap();
    let first = fetch_next(&mut unchanged, Duration::ZERO).unwrap().unwrap();
    assert_eq!(first.id, PuzzleId::new("low"));
    assert_eq!(
        unchanged.submit_move("e7e6", Duration::ZERO),
        Ok(MoveResult::Wrong)
    );
    let next = fetch_next(&mut unchanged, Duration::ZERO).unwrap().unwrap();
    assert_eq!(next.id, PuzzleId::new("higher"));
}

#[test]
fn next_result_applies_after_replay_hint_and_other_state_changes() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    open_flow(&mut flow, "/tmp/next-race.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let request = flow.request_next().unwrap();
    let result = request.run(&Cancel::new());
    flow.replay().unwrap();
    flow.hint(Duration::ZERO).unwrap();
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings, Duration::ZERO).unwrap();
    flow.apply_next_result(result, Duration::ZERO).unwrap();
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p2"));
}

#[test]
fn a_clean_next_result_does_not_report_damaged_puzzles() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    open_flow(&mut flow, "/tmp/clean-next.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert!(flow.notice().is_none());
}

#[test]
fn acceptance_filter_change_keeps_board_and_no_match_names_filter() {
    let items = vec![
        (
            standard("both", "e2e4 e7e5", 1200)
                .tap(|p| p.themes = vec!["mate".into(), "fork".into()]),
            vec!["mate".into(), "fork".into()],
        ),
        (
            standard("other", "d2d4 d7d5", 1400).tap(|p| p.themes = vec!["mate".into()]),
            vec!["mate".into()],
        ),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/accept-filter.duckdb", Duration::ZERO);
    let before = flow.snapshot();
    let old_position = before.board.as_ref().unwrap().position.clone();
    let filter = PuzzleFilter::new(RatingRange {
        min: Rating::new(1100),
        max: Rating::new(1300),
    })
    .with_themes(vec!["mate".into(), "fork".into()]);
    let effects = flow.apply(
        PuzzleAction::SetFilter(filter.clone()),
        Duration::from_millis(100),
    );
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Next(_)))
    );
    let changing = flow.snapshot();
    assert!(changing.loading_next);
    assert_eq!(changing.phase, PuzzleTabPhase::Solving);
    assert!(changing.board.is_some());
    assert_eq!(changing.board.as_ref().unwrap().position, old_position);
    assert_eq!(changing.filter, filter);
    drive_effects(&mut flow, effects, Duration::from_millis(100));
    let after = flow.snapshot();
    assert!(!after.loading_next);
    assert_eq!(after.board.as_ref().unwrap().id, PuzzleId::new("both"));
    assert!(!after.board.as_ref().unwrap().themes.is_empty());

    let empty = PuzzleFilter::new(RatingRange {
        min: Rating::new(1100),
        max: Rating::new(1300),
    })
    .with_themes(vec!["missing".into()]);
    let effects = flow.apply(
        PuzzleAction::SetFilter(empty.clone()),
        Duration::from_millis(200),
    );
    drive_effects(&mut flow, effects, Duration::from_millis(200));
    let ended = flow.snapshot();
    assert_eq!(
        ended.phase,
        PuzzleTabPhase::Ended(EndReason::NoMatchingPuzzles)
    );
    assert_eq!(ended.filter, empty);
    assert!(ended.board.is_none());
    let invalid = PuzzleFilter::new(RatingRange {
        min: Rating::new(1500),
        max: Rating::new(1400),
    });
    let effects = flow.apply(PuzzleAction::SetFilter(invalid), Duration::from_millis(300));
    assert!(effects.is_empty());
    assert_eq!(
        flow.snapshot().error,
        Some(SolvePuzzlesError::InvalidSettings)
    );
}

#[test]
fn acceptance_exhausted_offers_start_over_and_change_filter() {
    let items = vec![(standard("only", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/accept-exhausted.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(100),
    );
    next_tab(&mut flow, Duration::from_millis(200));
    let ended = flow.snapshot();
    assert_eq!(ended.phase, PuzzleTabPhase::Ended(EndReason::AllShown));
    assert_eq!(ended.progress.solved, 1);
    let effects = flow.apply(PuzzleAction::StartOver, Duration::from_millis(300));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Next(_)))
    );
    drive_effects(&mut flow, effects, Duration::from_millis(300));
    let started = flow.snapshot();
    assert_eq!(started.phase, PuzzleTabPhase::Solving);
    assert_eq!(started.progress.solved, 0);
    assert_eq!(started.board.as_ref().unwrap().id, PuzzleId::new("only"));
}
