//! Tests for engine play.

use super::*;

#[tokio::test]
async fn engine_search_uses_strength_and_clock_and_reply_plays_move() {
    let engine = FakeEngine::new();
    let (tx, rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(rx));
    let (setup, options) = clock_engine_setup(vec![OptionValue::Spin {
        name: "Threads".into(),
        value: 2,
    }]);
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    let request = engine.requests().pop().unwrap();
    assert!(request.moves.is_empty());
    assert_eq!(request.multipv.get(), 1);
    assert_clock_request(request.limit);
    assert_eq!(engine.configured_options(), vec![options]);
    assert_eq!(
        game.state(),
        &GameState::EngineThinking {
            side: Color::White,
            paused: None
        }
    );
    assert!(matches!(
        game.make_move(start_move("d2d4"), Timestamp(100)),
        Err(PlayError::NotPlayersTurn)
    ));
    tx.send(Ok(search_end(Some(start_move("e2e4"))))).unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(500)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MovePlayed {
            side: Color::White,
            mv: start_move("e2e4"),
            san: "e4".into(),
        }]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    assert_eq!(game.clock_times(Timestamp(500)).white, Some(Millis(60_500)));
    game.close().await;
}

#[tokio::test]
async fn engine_strength_depth_nodes_and_movetime_map_to_search_limits() {
    for (strength, expected) in [
        (Strength::Depth(12), "depth"),
        (Strength::Nodes(99), "nodes"),
        (Strength::MoveTime(Millis(250)), "time"),
    ] {
        let engine = FakeEngine::new();
        engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
        let setup = game_setup(
            engine_side("Engine", strength, TimeControl::Unlimited),
            human_side("Human", TimeControl::Unlimited),
        );
        let game = TestGame::start(
            setup,
            engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
            Timestamp(0),
        )
        .await
        .unwrap();
        engine.wait_searches(1).await;
        let limit = engine.requests().pop().unwrap().limit;
        match (expected, limit) {
            ("depth", SearchLimit::Depth(12)) => {}
            ("nodes", SearchLimit::Nodes(99)) => {}
            ("time", SearchLimit::MoveTime(duration)) => {
                assert_eq!(duration, std::time::Duration::from_millis(250));
            }
            other => panic!("unexpected limit {other:?}"),
        }
        game.close().await;
    }
}

#[tokio::test]
async fn engine_no_move_pauses_and_ending_records_illegal_move() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Ok(SearchEnd {
        best_move: BestMove::None,
        ponder: None,
    })));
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
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(200)).unwrap();
    assert!(matches!(
        update.events.as_slice(),
        [GameEvent::EngineFailed {
            side: Color::White,
            failure: EngineFailure::NoMove
        }]
    ));
    assert_eq!(
        game.state(),
        &GameState::EngineThinking {
            side: Color::White,
            paused: Some(EngineFailure::NoMove)
        }
    );
    let update = game
        .resolve_engine_failure(EngineFailureChoice::End, Timestamp(300))
        .unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::GameOver {
            result: GameResult::BlackWins(WinReason::IllegalMove)
        }]
    );
    assert_eq!(
        tag(&game, "Termination").as_deref(),
        Some("Rules infraction")
    );
    assert!(matches!(
        game.resolve_engine_failure(EngineFailureChoice::End, Timestamp(300)),
        Err(PlayError::NoEngineFailure)
    ));
    game.close().await;
}

#[tokio::test]
async fn engine_reply_while_paused_is_rejected() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Ok(SearchEnd {
        best_move: BestMove::None,
        ponder: None,
    })));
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
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(200)).unwrap();
    assert!(matches!(
        game.apply_background(
            wrong_engine_reply(SearchToken::new(1), Color::White),
            Timestamp(250)
        ),
        Err(PlayError::EnginePaused)
    ));
    game.close().await;
}

#[tokio::test]
async fn engine_failure_restart_plays_on_and_later_silence_can_end() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Ok(SearchEnd {
        best_move: BestMove::None,
        ponder: None,
    })));
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(start_move(
        "e2e4",
    ))))));
    engine.push_search(FakeSearch::Immediate(Err(EngineError::Silent)));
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
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(100)).unwrap();
    let update = game
        .resolve_engine_failure(EngineFailureChoice::Restart, Timestamp(200))
        .unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::EngineRestarted { side: Color::White }]
    );
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(300)).unwrap();
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    play(&mut game, "e7e5", Timestamp(400));
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(500)).unwrap();
    assert!(matches!(
        update.events.as_slice(),
        [GameEvent::EngineFailed {
            side: Color::White,
            failure: EngineFailure::Engine(EngineError::Silent)
        }]
    ));
    game.resolve_engine_failure(EngineFailureChoice::End, Timestamp(500))
        .unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Abandonment))
    );
    assert_eq!(tag(&game, "Termination").as_deref(), Some("Abandoned"));
    game.close().await;
}

#[tokio::test]
async fn engine_illegal_move_text_pauses_and_ending_records_rules_infraction() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Ok(SearchEnd {
        best_move: BestMove::Illegal {
            text: "e2e5".into(),
        },
        ponder: None,
    })));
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
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(100)).unwrap();
    assert!(matches!(
        update.events.as_slice(),
        [GameEvent::EngineFailed {
            side: Color::White,
            failure: EngineFailure::IllegalMove { text }
        }] if text == "e2e5"
    ));
    let update = game
        .resolve_engine_failure(EngineFailureChoice::End, Timestamp(100))
        .unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::GameOver {
            result: GameResult::BlackWins(WinReason::IllegalMove)
        }]
    );
    game.close().await;
}

#[tokio::test]
async fn engine_move_at_the_flag_deadline_times_out_without_moving() {
    let engine = FakeEngine::new();
    let (tx, rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(rx));
    let setup = game_setup(
        engine_side("Engine", Strength::TimeControl, timed(1_000, 0)),
        human_side("Human", timed(1_000, 0)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    tx.send(Ok(search_end(Some(start_move("e2e4"))))).unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(1_000)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::GameOver {
            result: GameResult::BlackWins(WinReason::Timeout)
        }]
    );
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Timeout))
    );
    assert_eq!(game.tree().main_line().count(), 1);
    game.close().await;
}

#[tokio::test]
async fn clock_tick_timeout_cancels_the_running_engine_search() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(Some(start_move(
        "e2e4",
    ))))));
    let setup = game_setup(
        engine_side("Engine", Strength::TimeControl, timed(1_000, 0)),
        human_side("Human", timed(1_000, 0)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    let update = game.tick(Timestamp(1_000)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::GameOver {
            result: GameResult::BlackWins(WinReason::Timeout)
        }]
    );
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while engine.cancelled_count() == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    game.close().await;
    assert_eq!(engine.closed_count(), 1);
}

#[tokio::test]
async fn takeback_while_engine_thinks_cancels_and_discards_the_old_reply() {
    let engine = FakeEngine::new();
    let (old_tx, old_rx) = tokio::sync::oneshot::channel();
    let (new_tx, new_rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(old_rx));
    engine.push_search(FakeSearch::Wait(new_rx));
    let setup = game_setup(
        human_side("Human", timed(10_000, 0)),
        engine_side("Engine", Strength::Depth(5), timed(10_000, 0)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    play(&mut game, "e2e4", Timestamp(100));
    engine.wait_searches(1).await;
    let old_token = game.active_search_token().unwrap();
    game.take_back(Takeback::Last, Timestamp(200)).unwrap();
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert_eq!(game.active_search_token(), None);
    assert_eq!(game.tree().main_line().count(), 1);
    assert_eq!(game.clock_times(Timestamp(200)).white, Some(Millis(10_000)));
    let fen = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let e5 = move_at(fen, "e7e5");
    old_tx.send(Ok(search_end(Some(e5)))).unwrap();
    tokio::task::yield_now().await;
    play(&mut game, "e2e4", Timestamp(300));
    engine.wait_searches(2).await;
    let new_token = game.active_search_token().unwrap();
    assert_ne!(new_token, old_token);
    assert!(matches!(
        game.apply_background(stale_reply(old_token, e5), Timestamp(300)),
        Err(PlayError::StaleBackground { token }) if token == old_token
    ));
    assert!(game.active_cancel.is_some());
    new_tx
        .send(Ok(search_end(Some(move_at(fen, "d7d5")))))
        .unwrap();
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(300)).unwrap();
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert_eq!(game.tree().main_line().count(), 3);
    game.close().await;
}

#[tokio::test]
async fn engine_failure_freezes_and_resumes_the_clock() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Err(EngineError::Silent)));
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(start_move(
        "e2e4",
    ))))));
    let setup = game_setup(
        engine_side("Engine", Strength::TimeControl, timed(1_000, 0)),
        human_side("Human", timed(1_000, 0)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(200)).unwrap();
    assert_eq!(game.clock_times(Timestamp(5_000)).white, Some(Millis(800)));
    let paused_tick = game.tick(Timestamp(5_000)).unwrap();
    assert!(paused_tick.events.is_empty());
    assert!(matches!(
        game.state(),
        GameState::EngineThinking {
            paused: Some(_),
            ..
        }
    ));
    game.resolve_engine_failure(EngineFailureChoice::Restart, Timestamp(5_000))
        .unwrap();
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(5_500)).unwrap();
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    assert_eq!(game.clock_times(Timestamp(5_500)).white, Some(Millis(300)));
    game.close().await;
}

#[tokio::test]
async fn crashed_engine_restarts_with_a_new_session_and_succeeds() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Err(EngineError::Crashed {
        stderr: vec!["boom".into()],
        stdout: Vec::new(),
    })));
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(start_move(
        "e2e4",
    ))))));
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
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(100)).unwrap();
    game.resolve_engine_failure(EngineFailureChoice::Restart, Timestamp(200))
        .unwrap();
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(300)).unwrap();
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    assert_eq!(engine.launch_count(), 2);
    assert_eq!(engine.closed_count(), 1);
    game.close().await;
    assert_eq!(engine.closed_count(), 2);
}

#[tokio::test]
async fn restart_launch_failure_pauses_again_until_the_game_is_ended() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Err(EngineError::Silent)));
    engine.push_launch(Ok(()));
    engine.push_launch(Err(EngineError::NotFound(PathBuf::from("/gone"))));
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
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(100)).unwrap();
    game.resolve_engine_failure(EngineFailureChoice::Restart, Timestamp(200))
        .unwrap();
    engine.wait_searches(1).await;
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(300)).unwrap();
    assert!(matches!(
        update.events.as_slice(),
        [GameEvent::EngineFailed {
            failure: EngineFailure::Engine(EngineError::NotFound(_)),
            ..
        }]
    ));
    assert_eq!(engine.launch_count(), 2);
    assert_eq!(engine.closed_count(), 1);
    game.resolve_engine_failure(EngineFailureChoice::End, Timestamp(300))
        .unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Abandonment))
    );
    game.close().await;
}

#[tokio::test]
async fn premove_after_an_engine_reply_starts_the_next_search() {
    let engine = FakeEngine::new();
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let e5 = move_at(after_e4, "e7e5");
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(e5)))));
    let after_nf3 = "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2";
    let nc6 = move_at(after_nf3, "b8c6");
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(nc6)))));
    let setup = game_setup(
        human_side("Human", timed(60_000, 0)),
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    play(&mut game, "e2e4", Timestamp(100));
    engine.wait_searches(1).await;
    game.set_premove(uci("g1f3")).unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(200)).unwrap();
    assert_eq!(
        update.events,
        vec![
            GameEvent::MovePlayed {
                side: Color::Black,
                mv: e5,
                san: "e5".into()
            },
            GameEvent::MovePlayed {
                side: Color::White,
                mv: start_move("g1f3"),
                san: "Nf3".into(),
            },
        ]
    );
    engine.wait_searches(2).await;
    assert_eq!(engine.requests()[1].moves.len(), 3);
    game.set_premove(uci("b1c3")).unwrap();
    game.cancel_premove().unwrap();
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(300)).unwrap();
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    game.close().await;
}

#[tokio::test]
async fn an_illegal_premove_after_an_engine_move_is_reported() {
    let engine = FakeEngine::new();
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    let e5 = move_at(after_e4, "e7e5");
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(e5)))));
    let setup = game_setup(
        human_side("Human", timed(60_000, 0)),
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    play(&mut game, "e2e4", Timestamp(100));
    engine.wait_searches(1).await;
    game.set_premove(uci("g1e3")).unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(200)).unwrap();
    assert_eq!(
        update.events,
        vec![
            GameEvent::MovePlayed {
                side: Color::Black,
                mv: e5,
                san: "e5".into(),
            },
            GameEvent::PremoveRejected {
                premove: uci("g1e3")
            },
        ]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert_eq!(game.tree().main_line().count(), 3);
    game.close().await;
}

#[tokio::test]
async fn engine_without_a_worker_pauses_and_all_wrong_inputs_fail() {
    let engine = FakeEngine::new();
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    let mut game = TestGame::prepare(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
    )
    .await
    .unwrap();
    assert_setup_and_paused_errors(&mut game);
    game.white_worker = None;
    let update = game.begin(Timestamp(0)).unwrap();
    assert!(matches!(
        update.events.as_slice(),
        [GameEvent::EngineFailed {
            failure: EngineFailure::Unavailable,
            ..
        }]
    ));
    assert!(matches!(
        game.make_move(start_move("e2e4"), Timestamp(10)),
        Err(PlayError::EnginePaused)
    ));
    assert!(matches!(
        game.set_premove(uci("e2e4")),
        Err(PlayError::EnginePaused)
    ));
    game.resolve_engine_failure(EngineFailureChoice::End, Timestamp(20))
        .unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Abandonment))
    );
    assert_over_turn_errors(&mut game);
    assert_over_result_errors(&mut game);
    assert!(matches!(
        game.take_back(Takeback::Last, Timestamp(30)),
        Err(PlayError::NothingToTakeBack)
    ));
    game.close().await;
}

#[tokio::test]
async fn engine_replies_in_wrong_game_states_are_rejected() {
    let mut noop = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    assert!(matches!(
        noop.apply_background(
            wrong_engine_reply(SearchToken::new(1), Color::White),
            Timestamp(0)
        ),
        Err(PlayError::NotEngineTurn)
    ));
    noop.resign(Color::White, Timestamp(0)).unwrap();
    assert!(matches!(
        noop.apply_background(
            wrong_engine_reply(SearchToken::new(1), Color::White),
            Timestamp(0)
        ),
        Err(PlayError::GameOver)
    ));
    let engine = FakeEngine::new();
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    let mut setup_game = TestGame::prepare(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
    )
    .await
    .unwrap();
    assert!(matches!(
        setup_game.apply_background(
            wrong_engine_reply(SearchToken::new(1), Color::White),
            Timestamp(0)
        ),
        Err(PlayError::NotStarted)
    ));
}

#[tokio::test]
async fn engine_replies_with_the_wrong_side_or_token_are_stale() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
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
    let token = game.active_search_token().unwrap();
    assert!(matches!(
        game.apply_background(wrong_engine_reply(token, Color::Black), Timestamp(0)),
        Err(PlayError::StaleBackground { .. })
    ));
    assert!(matches!(
        game.apply_background(
            wrong_engine_reply(SearchToken::new(99), Color::White),
            Timestamp(0)
        ),
        Err(PlayError::StaleBackground { .. })
    ));
    game.close().await;
}

#[tokio::test]
async fn engine_move_object_that_is_illegal_in_the_position_pauses_with_text() {
    let engine = FakeEngine::new();
    let illegal = Move::Normal {
        role: shakmaty::Role::Pawn,
        from: shakmaty::Square::E2,
        capture: None,
        to: shakmaty::Square::E5,
        promotion: None,
    };
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(illegal)))));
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
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(100)).unwrap();
    assert!(matches!(
        update.events.as_slice(),
        [GameEvent::EngineFailed {
            failure: EngineFailure::IllegalMove { text },
            ..
        }] if !text.is_empty()
    ));
    game.close().await;
}
