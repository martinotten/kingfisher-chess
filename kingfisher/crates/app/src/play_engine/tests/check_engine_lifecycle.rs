//! Tests for engine lifecycle.

use super::*;

#[tokio::test]
async fn engine_start_configure_failures_name_the_side_and_close_sessions() {
    let engine = FakeEngine::new();
    engine.push_configure(Err(EngineError::RejectedOption {
        name: "Hash".into(),
        reason: crate::run_engine::OptionRejection::OutOfRange,
    }));
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    let error = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(
        error,
        PlayError::EngineStart {
            side: Color::White,
            source: EngineError::RejectedOption { .. }
        }
    ));
    assert_eq!(engine.closed_count(), 1);
    let engine = FakeEngine::new();
    engine.push_launch(Ok(()));
    engine.push_launch(Err(EngineError::NotFound(PathBuf::from("/missing"))));
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
    );
    let error = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(
        error,
        PlayError::EngineStart {
            side: Color::Black,
            source: EngineError::NotFound(_)
        }
    ));
    assert_eq!(engine.launch_count(), 2);
    assert_eq!(engine.closed_count(), 1);
}

#[tokio::test]
async fn closing_one_game_stops_its_engine_without_touching_another() {
    let engine_a = FakeEngine::new();
    engine_a.push_search(FakeSearch::WaitCancel(Ok(search_end(Some(start_move(
        "e2e4",
    ))))));
    let engine_b = FakeEngine::new();
    let (tx_b, rx_b) = tokio::sync::oneshot::channel();
    engine_b.push_search(FakeSearch::Wait(rx_b));
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    let game_a = TestGame::start(
        setup.clone(),
        engine_deps(&engine_a, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let mut game_b = TestGame::start(
        setup,
        engine_deps(&engine_b, Arc::new(FakeBooks::default()), 8),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine_a.wait_searches(1).await;
    engine_b.wait_searches(1).await;
    tokio::time::timeout(std::time::Duration::from_secs(1), game_a.close())
        .await
        .unwrap();
    assert_eq!(engine_a.closed_count(), 1);
    assert_eq!(engine_b.closed_count(), 0);
    tx_b.send(Ok(search_end(Some(start_move("d2d4"))))).unwrap();
    let event = game_b.next_background().await.unwrap();
    let update = game_b.apply_background(event, Timestamp(100)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MovePlayed {
            side: Color::White,
            mv: start_move("d2d4"),
            san: "d4".into(),
        }]
    );
    game_b.close().await;
    assert_eq!(engine_b.closed_count(), 1);
}

#[tokio::test(start_paused = true)]
async fn closing_a_game_with_a_hanging_engine_close_stays_bounded() {
    let engine = FakeEngine::new();
    engine.hang_close();
    let setup = game_setup(
        human_side("Human", timed(60_000, 0)),
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
    );
    let game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let started = tokio::time::Instant::now();
    tokio::time::timeout(std::time::Duration::from_secs(5), game.close())
        .await
        .unwrap();
    assert!(started.elapsed() <= std::time::Duration::from_secs(5));
}

#[tokio::test]
async fn dropping_a_game_cancels_its_engine_job_and_closes_the_session() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    let game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    drop(game);
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while engine.closed_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(engine.closed_count(), 1);
}

#[tokio::test]
async fn engine_search_cancelled_with_error_closes_its_session() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::WaitCancelError(EngineError::Silent));
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    game.resign(Color::White, Timestamp(0)).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while engine.closed_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(engine.closed_count(), 1);
    game.close().await;
}

#[tokio::test]
async fn black_engine_launch_failure_with_a_human_white_has_no_session_to_close() {
    let engine = FakeEngine::new();
    engine.push_launch(Err(EngineError::NotFound(PathBuf::from("/missing"))));
    let setup = game_setup(
        human_side("Human", timed(60_000, 0)),
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
    );
    let error = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(
        error,
        PlayError::EngineStart {
            side: Color::Black,
            ..
        }
    ));
    assert_eq!(engine.closed_count(), 0);
}

#[tokio::test]
async fn the_event_stream_runs_beside_inputs_and_ends_on_close() {
    let engine = FakeEngine::new();
    let (tx, rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(rx));
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
    let setup = game_setup(
        human_side("Human", timed(60_000, 0)),
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
    );
    let (mut game, mut events) = PlayGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
        &Cancel::new(),
    )
    .await
    .unwrap();
    let waiter = tokio::spawn(async move {
        let event = next_event(&mut events).await;
        (events, event)
    });
    tokio::task::yield_now().await;
    play(&mut game, "e2e4", Timestamp(100));
    game.set_premove(uci("g1f3")).unwrap();
    engine.wait_searches(1).await;
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    tx.send(Ok(search_end(Some(move_at(after_e4, "e7e5")))))
        .unwrap();
    let (mut events, event) = waiter.await.unwrap();
    let event = event.unwrap();
    let update = game.apply_background(event, Timestamp(200)).unwrap();
    assert_eq!(update.events.len(), 2);
    assert!(matches!(
        game.state(),
        GameState::EngineThinking {
            side: Color::Black,
            paused: None
        }
    ));
    game.close().await;
    assert!(next_event(&mut events).await.is_none());
}

#[tokio::test]
async fn the_event_stream_ends_when_a_game_is_dropped() {
    let TestGame { game, mut events } = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    drop(game);
    assert!(next_event(&mut events).await.is_none());
}

#[tokio::test]
async fn cancelled_prepare_and_cancel_during_configure_close_sessions() {
    let cancel = Cancel::new();
    cancel.cancel();
    let setup = hvh_setup(timed(60_000, 0));
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    assert!(matches!(
        PlayGame::prepare(setup.clone(), deps, &cancel).await,
        Err(PlayError::StartCancelled)
    ));
    let closed = Arc::new(AtomicUsize::new(0));
    let launcher = Arc::new(CancelOnConfigureLauncher {
        closed: Arc::clone(&closed),
    });
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(1), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    let deps = PlayDeps::new(
        launcher,
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let cancel = Cancel::new();
    assert!(matches!(
        PlayGame::prepare(setup, deps, &cancel).await,
        Err(PlayError::StartCancelled)
    ));
    assert_eq!(closed.load(Ordering::SeqCst), 1);
}
