//! Moves, hints, solutions and the verdict on one puzzle.

use super::*;

#[test]
fn moves_hints_and_replay_change_state_immediately_without_io() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec!["opening".into()]),
        (standard("p2", "d2d4 d7d5", 1300), vec!["endgame".into()]),
    ];
    let (mut flow, db, sessions) = setup(items);
    open_flow(&mut flow, "/tmp/puzzles.duckdb", 7).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(db.queries().len(), 1);
    assert_eq!(
        flow.session()
            .unwrap()
            .state()
            .attempt()
            .unwrap()
            .position()
            .turn(),
        shakmaty::Color::Black
    );
    assert_eq!(
        flow.submit_move("e7e4", Duration::ZERO),
        Err(SolvePuzzlesError::IllegalMove)
    );
    assert_eq!(sessions.write_count(), 0);
    assert_eq!(
        flow.submit_move("e7e6", Duration::from_millis(5)),
        Ok(MoveResult::Wrong)
    );
    assert_eq!(sessions.write_count(), 0);
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(
        flow.submit_move("e7e5", Duration::ZERO),
        Err(SolvePuzzlesError::NotWaiting)
    );
    assert_eq!(
        flow.hint(Duration::ZERO),
        Err(SolvePuzzlesError::NotWaiting)
    );
    assert_eq!(
        flow.session_save_deadline(),
        Some(Duration::from_millis(300))
    );

    flow.replay().unwrap();
    assert_eq!(
        flow.session_save_deadline(),
        Some(Duration::from_millis(300))
    );
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(
        flow.submit_move("e7e5", Duration::from_millis(10)),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(
        flow.reveal_solution(Duration::ZERO),
        Err(SolvePuzzlesError::NotWaiting)
    );

    let next = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(next.id, PuzzleId::new("p2"));
    assert_eq!(flow.hint(Duration::ZERO), Ok(HintStep::Piece));
    assert_eq!(flow.hint(Duration::ZERO), Ok(HintStep::Target));
    assert_eq!(flow.hint(Duration::from_millis(20)), Ok(HintStep::Solution));
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Failed)
    );
    let attempt = flow.session().unwrap().state().attempt().unwrap();
    assert_eq!(attempt.played().len(), 2);
    assert_eq!(attempt.hint(), HintStep::Solution);
}

#[test]
fn hint_then_correct_move_is_solved_with_help_and_does_not_raise_progressive() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
        (standard("p3", "c2c4 c7c5", 1400), vec![]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/help.duckdb", 5).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.hint(Duration::ZERO).unwrap();
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::SolvedWithHelp)
    );
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(flow.settings().range.min.value(), 1000);
    assert_eq!(flow.settings().range.max.value(), 1500);
    assert_eq!(flow.session().unwrap().filter().range.max.value(), 1500);
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p2"));
    let _ = sessions;
}

#[test]
fn multi_move_lines_castling_promotion_black_and_en_passant_work() {
    let ep_fen = "rnbqkbnr/ppp1pppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
    let items = vec![
        (standard("line", "e2e4 e7e5 g1f3 b8c6", 1200), vec![]),
        (
            puzzle(
                "mate",
                "7k/5ppp/8/8/8/8/5PPP/R1Q3K1 b - - 0 1",
                "f7f6 a1a8",
                1300,
            ),
            vec![],
        ),
        (
            standard("castle", "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 e1h1 h7h6", 1200),
            vec![],
        ),
        (
            puzzle(
                "promo",
                "8/P6k/8/8/8/8/p6K/8 w - - 0 1",
                "a7a8q a2a1n",
                1200,
            ),
            vec![],
        ),
        (
            puzzle(
                "black",
                "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
                "e7e5 g1f3",
                1200,
            ),
            vec![],
        ),
        (puzzle("ep", ep_fen, "d4e3 g1f3", 1200), vec![]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let _ = sessions;
    open_flow(&mut flow, "/tmp/moves.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("e7e5", Duration::ZERO),
        Ok(MoveResult::Correct { finished: false })
    );
    let attempt = flow.session().unwrap().state().attempt().unwrap();
    assert_eq!(attempt.played().len(), 3);
    assert_eq!(attempt.played()[2].uci, "g1f3");
    assert_eq!(attempt.position().turn(), shakmaty::Color::Black);
    assert_eq!(
        flow.submit_move("b8c6", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("c1c8", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    // Castling with the long UCI spelling is the same move as e1g1.
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    for reply in ["e7e5", "b8c6", "a7a6"] {
        assert_eq!(
            flow.submit_move(reply, Duration::ZERO),
            Ok(MoveResult::Correct { finished: false })
        );
    }
    assert_eq!(
        flow.submit_move("h7h6", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    // Promotion and en passant lines parse and play from their FENs.
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("a2a1n", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("g1f3", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("g1f3", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
}

#[test]
fn error_messages_and_puzzle_id_text_are_readable() {
    let path = PathBuf::from("/tmp/x");
    let errors = [
        SolvePuzzlesError::NoDatabase,
        SolvePuzzlesError::InvalidSettings,
        SolvePuzzlesError::DatabaseNotFound(path.clone()),
        SolvePuzzlesError::NotADatabase(path.clone()),
        SolvePuzzlesError::LegacyDatabase(path.clone()),
        SolvePuzzlesError::NewerDatabase { version: 3 },
        SolvePuzzlesError::Locked(path.clone()),
        SolvePuzzlesError::ReadOnlyFolder(path.clone()),
        SolvePuzzlesError::DiskFull(path.clone()),
        SolvePuzzlesError::DatabaseFailed("detail".into()),
        SolvePuzzlesError::SessionStorage(path),
        SolvePuzzlesError::SessionFailed("encode".into()),
        SolvePuzzlesError::IllegalMove,
        SolvePuzzlesError::NotWaiting,
        SolvePuzzlesError::NoPuzzle,
        SolvePuzzlesError::InvalidPuzzle,
        SolvePuzzlesError::Cancelled,
    ];
    for error in errors {
        assert!(!error.to_string().is_empty());
    }
    let id = PuzzleId::new("abc");
    assert_eq!(id.as_str(), "abc");
    assert_eq!(id.to_string(), "abc");
    let line = PuzzleLine::parse(START_FEN, "e2e4 e7e5").unwrap();
    assert_eq!(line.len(), 2);
    assert_eq!(position_of(&line), shakmaty::Color::Black);
}

fn position_of(line: &PuzzleLine) -> shakmaty::Color {
    line.position_after(1).unwrap().turn()
}

#[test]
fn attempt_getters_ranges_and_reveal_paths_are_covered() {
    assert_eq!(
        RatingRange::new(Rating::new(1200), Rating::new(1200)),
        Some(RatingRange {
            min: Rating::new(1200),
            max: Rating::new(1200),
        })
    );
    assert_eq!(RatingRange::new(Rating::new(1300), Rating::new(1200)), None);
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5 g1f3", 1200), vec![]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let _ = sessions;
    open_flow(&mut flow, "/tmp/reveal.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    {
        let attempt = flow.session().unwrap().state().attempt().unwrap();
        assert_eq!(attempt.line().len(), 2);
        assert_eq!(attempt.hint(), HintStep::None);
    }
    flow.reveal_solution(Duration::from_millis(1)).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    // Revealing again on an already failed puzzle keeps the failed state.
    flow.reveal_solution(Duration::from_millis(2)).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    // Odd-length lines finish after the last automatic reply.
    let next = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(next.id, PuzzleId::new("p2"));
    assert_eq!(
        flow.submit_move("d7d5", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    // Starting over clears the two results and makes them available again.
    flow.start_over(2, Duration::ZERO).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("d7d5", Duration::ZERO).unwrap();
    // Skip to end through start over on a single puzzle.
    let (mut ended, _db2, _sessions2) = setup(vec![(standard("solo", "e2e4 e7e5", 1200), vec![])]);
    open_flow(&mut ended, "/tmp/ended.duckdb", 1).unwrap();
    let _ = fetch_next(&mut ended, Duration::ZERO).unwrap();
    ended.submit_move("e7e5", Duration::ZERO).unwrap();
    assert!(fetch_next(&mut ended, Duration::ZERO).unwrap().is_none());
    assert_eq!(ended.replay().err(), Some(SolvePuzzlesError::NoPuzzle));
    assert_eq!(
        ended.hint(Duration::ZERO),
        Err(SolvePuzzlesError::NotWaiting)
    );
    assert_eq!(
        ended.reveal_solution(Duration::ZERO),
        Err(SolvePuzzlesError::NotWaiting)
    );
}

#[test]
fn solving_methods_report_no_database_without_changing_state() {
    let mut flow = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    assert_eq!(
        flow.submit_move("e2e4", Duration::ZERO).err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
    assert_eq!(
        flow.hint(Duration::ZERO).err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
    assert_eq!(
        flow.reveal_solution(Duration::ZERO).err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
    assert_eq!(flow.replay().err(), Some(SolvePuzzlesError::NoDatabase));
    assert_eq!(
        flow.start_over(7, Duration::ZERO).err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
}

#[test]
fn acceptance_solve_animation_queue_wrong_takeback_and_underpromotion() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (
            puzzle(
                "promo",
                "8/P6k/8/8/8/8/p6K/8 w - - 0 1",
                "a7a8q a2a1n",
                1300,
            ),
            vec![],
        ),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let _ = sessions;
    start_tab(&mut flow, "/tmp/accept-solve.duckdb", Duration::ZERO);
    let snapshot = flow.snapshot();
    let board = snapshot.board.as_ref().expect("board after open");
    assert_eq!(snapshot.phase, PuzzleTabPhase::Solving);
    assert!(snapshot.opponent_moving);
    assert_eq!(board.turn, shakmaty::Color::Black);
    assert_eq!(board.solver, shakmaty::Color::Black);
    assert_eq!(
        board.last_move,
        Some((shakmaty::Square::E2, shakmaty::Square::E4))
    );
    assert_eq!(board.hint, HintStep::None);
    assert_eq!(
        board.solution.as_ref(),
        &["e2e4".to_owned(), "e7e5".to_owned()]
    );

    // Premature input during the opponent move is queued, never counted wrong.
    let effects = flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(50),
    );
    assert!(effects.is_empty());
    assert_eq!(flow.snapshot().queued_move.as_deref(), Some("e7e5"));
    assert_eq!(flow.snapshot().progress.wrong, 0);
    let effects = flow.apply(PuzzleAction::FinishOpponentMove, Duration::from_millis(250));
    assert!(effects.is_empty());
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.progress.solved, 1);
    assert_eq!(
        snapshot.board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Solved)
    );

    next_tab(&mut flow, Duration::from_millis(300));
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::from_millis(550));
    flow.apply(
        PuzzleAction::SubmitMove("a2a1q".into()),
        Duration::from_millis(600),
    );
    // The underpromotion is the listed move and works.
    let effects = flow.apply(PuzzleAction::Replay, Duration::from_millis(700));
    assert!(effects.is_empty());
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::from_millis(950));
    let effects = flow.apply(
        PuzzleAction::SubmitMove("a2a1n".into()),
        Duration::from_millis(1000),
    );
    assert!(effects.is_empty());
    assert_eq!(
        flow.snapshot().board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Failed)
    );

    // Take a fresh wrong move to check show, automatic take-back and single count.
    let (mut flow2, _db2, _sessions2) = setup(vec![(standard("wrong", "e2e4 e7e5", 1200), vec![])]);
    start_tab(&mut flow2, "/tmp/accept-wrong.duckdb", Duration::ZERO);
    flow2.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow2.apply(
        PuzzleAction::SubmitMove("e7e6".into()),
        Duration::from_millis(100),
    );
    let shown = flow2.snapshot();
    assert_eq!(
        shown.board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Failed)
    );
    assert!(shown.wrong_move_pending);
    assert_eq!(shown.progress.wrong, 1);
    assert_eq!(shown.history.len(), 1);
    assert!(shown.board.as_ref().unwrap().last_move.is_some());
    let effects = flow2.apply(PuzzleAction::Timer, Duration::from_millis(800));
    assert!(
        effects
            .iter()
            .all(|effect| matches!(effect, PuzzleEffect::Write(_)))
    );
    let taken_back = flow2.snapshot();
    assert!(!taken_back.wrong_move_pending);
    assert_eq!(taken_back.progress.wrong, 1);
    assert_eq!(taken_back.history.len(), 1);
    assert!(matches!(flow2.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(
        taken_back.board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Failed)
    );
}

#[test]
fn acceptance_hints_solution_replay_arrows_and_auto_next() {
    let items = vec![
        (standard("p1", "e2e4 e7e5 g1f3 b8c6", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/accept-hints.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(PuzzleAction::Hint, Duration::from_millis(10));
    let first = flow.snapshot();
    let board = first.board.as_ref().unwrap();
    assert_eq!(board.hint, HintStep::Piece);
    assert_eq!(board.hint_piece, Some(shakmaty::Square::E7));
    assert_eq!(board.hint_target, None);
    flow.apply(PuzzleAction::Hint, Duration::from_millis(20));
    let second = flow.snapshot();
    let board = second.board.as_ref().unwrap();
    assert_eq!(board.hint, HintStep::Target);
    assert_eq!(board.hint_piece, Some(shakmaty::Square::E7));
    assert_eq!(board.hint_target, Some(shakmaty::Square::E5));

    flow.apply(PuzzleAction::Hint, Duration::from_millis(30));
    let shown = flow.snapshot();
    assert_eq!(
        shown.board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(shown.progress.wrong, 1);
    assert_eq!(shown.board.as_ref().unwrap().solution.len(), 4);
    flow.apply(PuzzleAction::ReplayBack, Duration::from_millis(40));
    let back = flow.snapshot();
    assert_eq!(back.board.as_ref().unwrap().replaying, Some(3));
    assert_eq!(back.board.as_ref().unwrap().position.fullmoves().get(), 2);
    flow.apply(PuzzleAction::ReplayStart, Duration::from_millis(50));
    assert_eq!(flow.snapshot().board.as_ref().unwrap().replaying, Some(0));
    assert_eq!(
        flow.snapshot().board.as_ref().unwrap().position.turn(),
        shakmaty::Color::White
    );
    flow.apply(PuzzleAction::ReplayForward, Duration::from_millis(60));
    flow.apply(PuzzleAction::ReplayEnd, Duration::from_millis(70));
    assert_eq!(flow.snapshot().board.as_ref().unwrap().replaying, Some(4));
    assert!(flow.snapshot().board.as_ref().unwrap().last_move.is_some());

    next_tab(&mut flow, Duration::from_millis(80));
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::from_millis(300));
    flow.apply(PuzzleAction::RevealSolution, Duration::from_millis(310));
    assert_eq!(flow.snapshot().progress.wrong, 2);
    assert_eq!(
        flow.snapshot().board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Failed)
    );

    // Solving with auto-next asks for the next puzzle immediately.
    let (mut auto_flow, _db2, _sessions2) = setup(vec![(standard("a", "e2e4 e7e5", 1200), vec![])]);
    let mut settings = PuzzleSettings::default();
    settings.auto_next = true;
    auto_flow.apply(PuzzleAction::SetSettings(settings), Duration::ZERO);
    start_tab(&mut auto_flow, "/tmp/accept-auto.duckdb", Duration::ZERO);
    auto_flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    let effects = auto_flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(10),
    );
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Next(_)))
    );
}

#[test]
fn acceptance_rating_and_themes_stay_hidden_until_result_and_choice_is_stored() {
    let store = Arc::new(MemoryStore::new());
    let items = vec![(
        standard("p1", "e2e4 e7e5", 1200).tap(|p| p.themes = vec!["mate".into()]),
        vec!["mate".into()],
    )];
    let db = FakeDatabase::new(items);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db, sessions).with_store(store.clone());
    let mut settings = PuzzleSettings::default();
    settings.hide_rating = true;
    let effects = flow.apply(PuzzleAction::SetSettings(settings), Duration::ZERO);
    drive_effects(&mut flow, effects, Duration::ZERO);
    assert!(
        store
            .read(SETTINGS_KEY)
            .unwrap()
            .contains("\"hide_rating\":true")
    );
    start_tab(&mut flow, "/tmp/accept-hidden.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    let hidden = flow.snapshot();
    let board = hidden.board.as_ref().unwrap();
    assert_eq!(board.rating, None);
    assert!(board.themes.is_empty());
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(10),
    );
    let revealed = flow.snapshot();
    let board = revealed.board.as_ref().unwrap();
    assert_eq!(board.rating, Some(Rating::new(1200)));
    assert_eq!(board.themes, vec!["mate".to_owned()]);
}

#[test]
fn acceptance_analyse_hands_a_puzzle_pgn_to_an_open_game_effect() {
    let items = vec![(standard("analyse", "e2e4 e7e5 g1f3 b8c6", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/accept-analyse.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    let effects = flow.apply(PuzzleAction::Analyse, Duration::from_millis(10));
    let pgn = match effects.as_slice() {
        [PuzzleEffect::OpenGame { pgn }] => pgn.clone(),
        _ => panic!("expected one OpenGame effect"),
    };
    assert!(pgn.contains("[FEN \""));
    assert!(pgn.contains("1. e4 e5 2. Nf3 Nc6"));
    let parsed = kingfisher_domain::parse_pgn::parse_pgn(&pgn);
    assert_eq!(parsed.len(), 1);
    assert!(parsed[0].notes.is_empty());
}

#[test]
fn a_wrong_move_takes_back_only_the_wrong_move_and_keeps_result_metadata() {
    let items = vec![(
        parallel_three_solver_move_puzzle().tap(|puzzle| puzzle.themes = vec!["fork".into()]),
        vec!["fork".into()],
    )];
    let (mut flow, _db, _sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.hide_rating = true;
    flow.apply(PuzzleAction::SetSettings(settings), Duration::ZERO);
    start_tab(&mut flow, "/tmp/takeback.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(10),
    );
    flow.apply(
        PuzzleAction::SubmitMove("b8c6".into()),
        Duration::from_millis(20),
    );
    let before_wrong = flow.snapshot().board.as_ref().unwrap().clone();
    assert_eq!(before_wrong.rating, None);
    assert!(before_wrong.themes.is_empty());
    assert_eq!(before_wrong.played.len(), 5);
    flow.apply(
        PuzzleAction::SubmitMove("a7a5".into()),
        Duration::from_millis(30),
    );
    let wrong = flow.snapshot();
    assert_eq!(wrong.progress.wrong, 1);
    assert!(wrong.wrong_move_pending);
    assert_eq!(
        wrong.board.as_ref().and_then(|board| board.outcome),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(
        wrong.board.as_ref().and_then(|board| board.rating),
        Some(Rating::new(1200))
    );
    flow.apply(PuzzleAction::Timer, Duration::from_millis(700));
    let back = flow.snapshot();
    let board = back.board.as_ref().unwrap();
    assert!(!back.wrong_move_pending);
    assert_eq!(back.progress.wrong, 1);
    assert_eq!(back.history.len(), 1);
    assert_eq!(board.played.len(), 5);
    assert_eq!(board.played.last().unwrap().uci, "f1b5");
    assert_eq!(board.position, before_wrong.position);
    assert_eq!(board.outcome, Some(PuzzleOutcome::Failed));
    assert_eq!(board.rating, Some(Rating::new(1200)));
    assert_eq!(board.themes, vec!["fork".to_owned()]);
    assert!(back.can_move);
    assert!(back.can_hint);
    assert!(back.can_reveal);
    assert!(!back.can_replay_solution);
}

fn parallel_three_solver_move_puzzle() -> Puzzle {
    standard("three", "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6", 1200)
}

#[test]
fn solved_with_help_allows_solution_steps_and_never_offers_a_failing_reveal() {
    let items = vec![(standard("help", "e2e4 e7e5 g1f3 b8c6", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/help-capabilities.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(PuzzleAction::Hint, Duration::from_millis(10));
    flow.apply(PuzzleAction::Hint, Duration::from_millis(20));
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(30),
    );
    flow.apply(
        PuzzleAction::SubmitMove("b8c6".into()),
        Duration::from_millis(40),
    );
    let solved = flow.snapshot();
    assert_eq!(
        solved.board.as_ref().and_then(|board| board.outcome),
        Some(PuzzleOutcome::SolvedWithHelp)
    );
    assert!(solved.can_replay_solution);
    assert!(solved.can_step_back);
    assert!(!solved.can_step_forward);
    assert!(solved.can_step_start);
    assert!(!solved.can_step_end);
    assert!(!solved.can_reveal);
    assert!(!solved.can_hint);
    assert!(solved.can_next);
    flow.apply(PuzzleAction::ReplayBack, Duration::from_millis(50));
    let back = flow.snapshot();
    assert_eq!(
        back.board.as_ref().and_then(|board| board.replaying),
        Some(3)
    );
    assert!(back.can_step_back);
    assert!(back.can_step_forward);
    assert!(back.can_step_start);
    assert!(back.can_step_end);
    flow.apply(PuzzleAction::ReplayForward, Duration::from_millis(60));
    let end = flow.snapshot();
    assert_eq!(
        end.board.as_ref().and_then(|board| board.replaying),
        Some(4)
    );
    assert!(!end.can_step_forward);
    flow.apply(PuzzleAction::ReplayStart, Duration::from_millis(70));
    let start = flow.snapshot();
    assert_eq!(
        start.board.as_ref().and_then(|board| board.replaying),
        Some(0)
    );
    assert!(!start.can_step_back);
    assert!(!start.can_step_start);
    flow.apply(PuzzleAction::ReplayEnd, Duration::from_millis(80));
    assert_eq!(
        flow.snapshot()
            .board
            .as_ref()
            .and_then(|board| board.replaying),
        Some(4)
    );
}

#[test]
fn pause_resume_and_hidden_deadlines_keep_the_owner_clock_authoritative() {
    let items = vec![(standard("clock", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/clock.duckdb", Duration::ZERO);
    assert_eq!(flow.next_deadline(), Some(Duration::from_millis(220)));
    flow.apply(PuzzleAction::Timer, Duration::from_millis(220));
    assert!(!flow.snapshot().opponent_moving);
    assert_eq!(flow.next_deadline(), Some(Duration::from_millis(300)));
    let effects = flow.apply(PuzzleAction::Timer, Duration::from_millis(300));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Write(_)))
    );
    drive_effects(&mut flow, effects, Duration::from_millis(300));
    assert_eq!(flow.next_deadline(), None);

    flow.apply(PuzzleAction::Pause, Duration::from_millis(5_000));
    let paused = flow.snapshot();
    assert_eq!(paused.elapsed_ms, 5_000);
    assert!(!paused.clock_running);
    flow.apply(PuzzleAction::Resume, Duration::from_millis(20_000));
    assert!(flow.snapshot().clock_running);
    assert_eq!(flow.snapshot().elapsed_ms, 5_000);
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(25_000),
    );
    let finished = flow.snapshot();
    assert_eq!(finished.progress.solved, 1);
    assert_eq!(finished.progress.total_time_ms, 10_000);
    assert_eq!(finished.history[0].elapsed_ms, 10_000);
    assert!(!finished.clock_running);
}

fn verdict(flow: &SolvePuzzles) -> Option<PuzzleVerdict> {
    flow.snapshot().board.as_ref().unwrap().verdict
}

#[test]
fn the_verdict_follows_the_attempt_and_the_first_result_stays_counted() {
    let items = vec![(parallel_three_solver_move_puzzle(), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/verdict.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    assert_eq!(verdict(&flow), None);
    let at = Duration::from_millis;
    flow.apply(PuzzleAction::SubmitMove("e7e6".into()), at(10));
    assert_eq!(verdict(&flow), Some(PuzzleVerdict::WrongMove));
    flow.apply(PuzzleAction::Timer, at(700));
    assert_eq!(verdict(&flow), Some(PuzzleVerdict::TryAgain));
    flow.apply(PuzzleAction::SubmitMove("e7e5".into()), at(710));
    assert_eq!(verdict(&flow), None);
    flow.apply(PuzzleAction::SubmitMove("b8c6".into()), at(720));
    flow.apply(PuzzleAction::SubmitMove("a7a6".into()), at(730));
    assert_eq!(verdict(&flow), Some(PuzzleVerdict::SolvedAfterFailure));
    let snapshot = flow.snapshot();
    assert_eq!((snapshot.progress.solved, snapshot.progress.wrong), (0, 1));

    // A puzzle reopened from the results starts without a verdict.
    flow.apply(PuzzleAction::OpenHistory(0), at(740));
    assert_eq!(verdict(&flow), None);
    flow.apply(PuzzleAction::RevealSolution, at(750));
    assert_eq!(verdict(&flow), Some(PuzzleVerdict::SolutionShown));
}

#[test]
fn a_clean_and_a_helped_solution_have_their_own_verdict() {
    for (hint, expected) in [
        (false, PuzzleVerdict::Solved),
        (true, PuzzleVerdict::SolvedWithHelp),
    ] {
        let (mut flow, _db, _sessions) = setup(vec![(standard("one", "e2e4 e7e5", 1200), vec![])]);
        start_tab(&mut flow, "/tmp/verdict-clean.duckdb", Duration::ZERO);
        flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
        if hint {
            flow.apply(PuzzleAction::Hint, Duration::ZERO);
        }
        flow.apply(PuzzleAction::SubmitMove("e7e5".into()), Duration::ZERO);
        assert_eq!(verdict(&flow), Some(expected));
    }
}
