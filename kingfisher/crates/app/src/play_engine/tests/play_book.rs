//! Tests for book play.

use super::*;

#[tokio::test]
async fn polyglot_book_plays_an_engine_move_without_starting_a_search() {
    let start_key = polyglot_hash(&Chess::new());
    let books = FakeBooks::with_binary(
        "book.bin",
        book_bytes(&[(start_key, move_data(12, 28, 0), 5)]),
    );
    let engine = FakeEngine::new();
    let mut setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    setup.book = Some(book_setup("book.bin", 1));
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(books), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(100)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MovePlayed {
            side: Color::White,
            mv: start_move("e2e4"),
            san: "e4".into(),
        }]
    );
    assert!(engine.requests().is_empty());
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    game.close().await;
}

#[tokio::test]
async fn polyglot_book_chains_until_the_ply_limit_then_searches() {
    let start_key = polyglot_hash(&Chess::new());
    let after_e4_position = Chess::new().play(start_move("e2e4")).unwrap();
    let after_e4_key = polyglot_hash(&after_e4_position);
    let books = FakeBooks::with_binary(
        "book.bin",
        book_bytes(&[
            (start_key, move_data(12, 28, 0), 1),
            (after_e4_key, move_data(52, 36, 0), 1),
        ]),
    );
    let engine = FakeEngine::new();
    let after_e4e5 = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2";
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(move_at(
        after_e4e5, "g1f3",
    ))))));
    let mut setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
    );
    setup.book = Some(book_setup("book.bin", 2));
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(books), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(100)).unwrap();
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(200)).unwrap();
    engine.wait_searches(1).await;
    let request = engine.requests().pop().unwrap();
    assert_eq!(request.moves.len(), 2);
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(300)).unwrap();
    assert_eq!(game.tree().main_line().count(), 4);
    assert_eq!(engine.launch_count(), 2);
    game.close().await;
}

#[tokio::test]
async fn broken_polyglot_book_pauses_the_engine_move() {
    let books = FakeBooks::with_binary("book.bin", vec![0_u8; 17]);
    let engine = FakeEngine::new();
    let mut setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    setup.book = Some(book_setup("book.bin", 5));
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(books), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(100)).unwrap();
    assert!(matches!(
        update.events.as_slice(),
        [GameEvent::EngineFailed {
            failure: EngineFailure::Book(BookFault::Broken { .. }),
            ..
        }]
    ));
    assert!(matches!(
        game.state(),
        GameState::EngineThinking {
            paused: Some(_),
            ..
        }
    ));
    game.close().await;
}

#[tokio::test]
async fn illegal_polyglot_move_pauses_and_can_end_the_game() {
    let start_key = polyglot_hash(&Chess::new());
    let books = FakeBooks::with_binary(
        "book.bin",
        book_bytes(&[(start_key, move_data(12, 36, 0), 5)]),
    );
    let engine = FakeEngine::new();
    let mut setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    setup.book = Some(book_setup("book.bin", 5));
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(books), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(100)).unwrap();
    assert!(matches!(
        update.events.as_slice(),
        [GameEvent::EngineFailed {
            failure: EngineFailure::Book(BookFault::IllegalMove { entry: 1, .. }),
            ..
        }]
    ));
    game.resolve_engine_failure(EngineFailureChoice::End, Timestamp(100))
        .unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Abandonment))
    );
    game.close().await;
}

#[tokio::test]
async fn prepare_start_reports_missing_book_and_panicking_reader() {
    use super::super::create_game::prepare_start;
    use super::super::resolve_setup::ResolvedSetup;
    let runtime = tokio::runtime::Handle::current();
    let resolved = ResolvedSetup {
        white: human_side("White", timed(60_000, 0)),
        black: human_side("Black", timed(60_000, 0)),
        date: "2026.12.30".into(),
        start: StartChoice::OpeningBook,
        book: None,
        colours: ColourChoice::FirstWhite,
        first_was_white: true,
        turns_board: false,
    };
    let mut random = RandomSource::seeded(1);
    let cancel = Cancel::new();
    let error = prepare_start(super::super::create_game::PrepareStart {
        resolved: &resolved,
        runtime: &runtime,
        books: Arc::new(FakeBooks::default()),
        random: &mut random,
        cancel: &cancel,
    })
    .await
    .err()
    .unwrap();
    assert!(matches!(
        error,
        PlayError::Setup(SetupError {
            field: SetupField::OpeningBook,
            problem: SetupProblem::MissingOpeningBook
        })
    ));
    let mut resolved = resolved;
    resolved.book = Some(book_setup("book.pgn", 4));
    let error = prepare_start(super::super::create_game::PrepareStart {
        resolved: &resolved,
        runtime: &runtime,
        books: Arc::new(PanicBooks),
        random: &mut random,
        cancel: &cancel,
    })
    .await
    .err()
    .unwrap();
    assert!(matches!(error, PlayError::Book(BookError::Io { .. })));
}

#[tokio::test]
async fn book_error_at_the_flag_deadline_times_out() {
    let books = FakeBooks::with_binary("book.bin", vec![0_u8; 17]);
    let engine = FakeEngine::new();
    let mut setup = game_setup(
        engine_side("Engine", Strength::TimeControl, timed(1_000, 0)),
        human_side("Human", timed(1_000, 0)),
    );
    setup.book = Some(book_setup("book.bin", 5));
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(books), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(1_000)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::GameOver {
            result: GameResult::BlackWins(WinReason::Timeout),
        }]
    );
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Timeout))
    );
    game.close().await;
}

#[tokio::test]
async fn takeback_cancels_a_pending_book_lookup() {
    let start_key = polyglot_hash(&Chess::new());
    let gate = Arc::new(std::sync::Barrier::new(2));
    let books = Arc::new(GatedBooks {
        gate: Arc::clone(&gate),
        bytes: book_bytes(&[(start_key, move_data(12, 28, 0), 1)]),
    });
    let engine = FakeEngine::new();
    let mut setup = game_setup(
        human_side("Human", timed(60_000, 0)),
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
    );
    setup.book = Some(book_setup("book.bin", 5));
    let mut game = TestGame::start(
        setup,
        PlayDeps::new(
            engine.arc(),
            books,
            tokio::runtime::Handle::current(),
            RandomSource::seeded(7),
        ),
        Timestamp(0),
    )
    .await
    .unwrap();
    play(&mut game, "e2e4", Timestamp(100));
    game.take_back(Takeback::Last, Timestamp(200)).unwrap();
    assert!(game.book_pending.is_none());
    let _ = gate.wait();
    game.close().await;
}

#[tokio::test]
async fn book_reply_without_a_pending_lookup_is_stale() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    let event = BackgroundEvent::Book(BookReply {
        token: SearchToken::new(1),
        result: Ok(Vec::new()),
    });
    assert!(matches!(
        game.apply_background(event, Timestamp(0)),
        Err(PlayError::StaleBackground { .. })
    ));
}

#[tokio::test]
async fn an_empty_polyglot_result_falls_back_to_the_engine() {
    let books = FakeBooks::with_binary("book.bin", book_bytes(&[(1, move_data(12, 28, 0), 1)]));
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(start_move(
        "e2e4",
    ))))));
    let mut setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    setup.book = Some(book_setup("book.bin", 5));
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(books), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(100)).unwrap();
    assert!(update.events.is_empty());
    engine.wait_searches(1).await;
    assert_eq!(engine.requests().len(), 1);
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(200)).unwrap();
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    game.close().await;
}

#[tokio::test]
async fn empty_book_fallback_without_a_worker_reports_unavailable() {
    let books = FakeBooks::with_binary("book.bin", book_bytes(&[(1, move_data(12, 28, 0), 1)]));
    let engine = FakeEngine::new();
    let mut setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    setup.book = Some(book_setup("book.bin", 5));
    let mut game = TestGame::prepare(setup, engine_deps(&engine, Arc::new(books), 7))
        .await
        .unwrap();
    game.white_worker = None;
    game.begin(Timestamp(0)).unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(100)).unwrap();
    assert!(matches!(
        update.events.as_slice(),
        [GameEvent::EngineFailed {
            failure: EngineFailure::Unavailable,
            ..
        }]
    ));
    game.close().await;
}
