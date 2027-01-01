//! Tests for game rules.

use super::*;

#[tokio::test]
async fn prepare_stays_in_setup_and_begin_starts_the_clock() {
    let setup = hvh_setup(timed(60_000, 1_000));
    let engine = NoopLauncher;
    let books = FakeBooks::default();
    let deps = PlayDeps::new(
        Arc::new(engine),
        Arc::new(books),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let mut game = TestGame::prepare(setup, deps).await.unwrap();
    assert_eq!(game.state(), &GameState::SettingUp);
    assert_eq!(game.claimable_draw(), None);
    assert_eq!(
        game.clock_times(Timestamp(9_999)).white,
        Some(Millis(60_000))
    );
    assert!(matches!(
        game.make_move(start_move("e2e4"), Timestamp(1)),
        Err(PlayError::NotStarted)
    ));
    assert!(matches!(
        game.tick(Timestamp(1)),
        Err(PlayError::NotStarted)
    ));
    assert!(matches!(
        game.abort(Timestamp(0)),
        Err(PlayError::NotStarted)
    ));
    game.begin(Timestamp(100)).unwrap();
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert!(matches!(
        game.begin(Timestamp(100)),
        Err(PlayError::AlreadyStarted)
    ));
    let times = game.clock_times(Timestamp(1_100));
    assert_eq!(times.white, Some(Millis(59_000)));
    assert_eq!(times.black, Some(Millis(60_000)));
}

#[tokio::test]
async fn player_moves_record_san_comment_tags_and_clocks() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 1_000)), Timestamp(0)).await;
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert_eq!(
        tree_tags(&game),
        vec![
            ("White".into(), "White".into()),
            ("Black".into(), "Black".into()),
            ("Date".into(), "2026.12.30".into()),
            ("Result".into(), "*".into()),
            ("TimeControl".into(), "60+1".into()),
        ]
    );
    assert_eq!(game.clock_times(Timestamp(0)).white, Some(Millis(60_000)));
    let update = game.make_move(start_move("e2e4"), Timestamp(100)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MovePlayed {
            side: Color::White,
            mv: start_move("e2e4"),
            san: "e4".into(),
        }]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    let times = game.clock_times(Timestamp(100));
    assert_eq!(times.white, Some(Millis(60_900)));
    assert_eq!(times.black, Some(Millis(60_000)));
    let tree = game.tree();
    let line: Vec<_> = tree.main_line().collect();
    assert_eq!(line.len(), 2);
    let node = tree.node(line[1]).unwrap();
    assert_eq!(node.comments(), &["[%clk 0:01:00.900]"]);
    assert_eq!(
        game.clock_times(Timestamp(1_100)).white,
        Some(Millis(60_900))
    );
    assert!(matches!(
        game.make_move(start_move("e2e4"), Timestamp(100)),
        Err(PlayError::IllegalMove)
    ));
}

#[tokio::test]
async fn flag_fall_wins_or_draws_according_to_mating_material() {
    let setup = hvh_setup(timed(1_000, 0));
    let mut game = hvh_game(setup, Timestamp(0)).await;
    let update = game.tick(Timestamp(1_000)).unwrap();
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
    assert_eq!(tag(&game, "Result").as_deref(), Some("0-1"));
    assert_eq!(tag(&game, "Termination").as_deref(), Some("Time forfeit"));
    assert!(game.tree().node(game.tree().root()).is_some());
    let mut setup = hvh_setup(timed(1_000, 0));
    setup.start = StartChoice::Fen("7k/8/8/8/8/8/4P3/4K3 w - - 0 1".into());
    let mut game = hvh_game(setup, Timestamp(0)).await;
    game.tick(Timestamp(1_000)).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::Draw(DrawReason::TimeoutCannotMate))
    );
    assert_eq!(tag(&game, "Termination").as_deref(), Some("Normal"));
}

#[tokio::test]
async fn a_move_at_the_flag_deadline_is_a_timeout_not_a_move() {
    let mut game = hvh_game(hvh_setup(timed(1_000, 0)), Timestamp(0)).await;
    let update = game
        .make_move(start_move("e2e4"), Timestamp(1_000))
        .unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::GameOver {
            result: GameResult::BlackWins(WinReason::Timeout)
        }]
    );
    assert!(game.tree().main_line().count() == 1);
    assert!(matches!(
        game.make_move(start_move("e2e4"), Timestamp(1_000)),
        Err(PlayError::GameOver)
    ));
    assert!(matches!(
        game.tick(Timestamp(1_001)),
        Err(PlayError::GameOver)
    ));
}

#[tokio::test]
async fn movement_after_over_and_wrong_state_inputs_are_typed_errors() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    assert!(matches!(
        game.tick(Timestamp(1_000)),
        Ok(ref update) if update.events.is_empty()
    ));
    game.resign(Color::White, Timestamp(0)).unwrap();
    assert!(matches!(
        game.make_move(start_move("e2e4"), Timestamp(2_000)),
        Err(PlayError::GameOver)
    ));
    assert!(matches!(
        game.tick(Timestamp(2_000)),
        Err(PlayError::GameOver)
    ));
    assert!(matches!(
        game.take_back(Takeback::Last, Timestamp(2_000)),
        Err(PlayError::NothingToTakeBack)
    ));
}

#[tokio::test]
async fn checkmate_stalemate_and_insufficient_material_end_the_game() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    for (index, text) in ["f2f3", "e7e5", "g2g4", "d8h4"].into_iter().enumerate() {
        play(&mut game, text, Timestamp(index as u64 * 10));
    }
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Checkmate))
    );
    assert_eq!(tag(&game, "Result").as_deref(), Some("0-1"));
    assert_eq!(tag(&game, "Termination").as_deref(), Some("Normal"));
    let mut setup = hvh_setup(timed(60_000, 0));
    setup.start = StartChoice::Fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1".into());
    let game = hvh_game_begin(&setup).await;
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::Draw(DrawReason::Stalemate))
    );
    let mut setup = hvh_setup(timed(60_000, 0));
    setup.start = StartChoice::Fen("7k/8/6K1/8/8/8/8/8 w - - 0 1".into());
    let game = hvh_game_begin(&setup).await;
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::Draw(DrawReason::InsufficientMaterial))
    );
}

#[tokio::test]
async fn threefold_and_fifty_move_draws_are_claimed_by_the_side_to_move() {
    let mut game = hvh_game(hvh_setup(timed(600_000, 0)), Timestamp(0)).await;
    for text in [
        "g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8",
    ] {
        play(&mut game, text, Timestamp(0));
    }
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert_eq!(game.claimable_draw(), Some(DrawReason::ThreefoldRepetition));
    assert!(matches!(
        game.claim_draw(Color::Black, Timestamp(0)),
        Err(PlayError::NotSideToMove { side: Color::Black })
    ));
    let update = game.claim_draw(Color::White, Timestamp(0)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::GameOver {
            result: GameResult::Draw(DrawReason::ThreefoldRepetition)
        }]
    );
    let mut setup = hvh_setup(timed(600_000, 0));
    setup.start = StartChoice::Fen("4k3/8/8/8/8/8/8/4KR2 w - - 99 1".into());
    let mut game = hvh_game(setup, Timestamp(0)).await;
    assert_eq!(game.claimable_draw(), None);
    game.make_move(
        move_at("4k3/8/8/8/8/8/8/4KR2 w - - 99 1", "f1f2"),
        Timestamp(0),
    )
    .unwrap();
    assert_eq!(game.claimable_draw(), Some(DrawReason::FiftyMoveRule));
    game.claim_draw(Color::Black, Timestamp(0)).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::Draw(DrawReason::FiftyMoveRule))
    );
}

#[tokio::test]
async fn fivefold_and_seventy_five_move_draws_end_automatically() {
    let mut game = hvh_game(hvh_setup(timed(600_000, 0)), Timestamp(0)).await;
    let cycle = ["g1f3", "g8f6", "f3g1", "f6g8"];
    for _ in 0..4 {
        for text in cycle {
            play(&mut game, text, Timestamp(0));
        }
    }
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::Draw(DrawReason::FivefoldRepetition))
    );
    let fen = "4k3/8/8/8/8/8/8/4KR2 w - - 149 1";
    let mut setup = hvh_setup(timed(600_000, 0));
    setup.start = StartChoice::Fen(fen.into());
    let mut game = hvh_game(setup, Timestamp(0)).await;
    game.make_move(move_at(fen, "f1f2"), Timestamp(0)).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::Draw(DrawReason::SeventyFiveMoveRule))
    );
}

#[tokio::test]
async fn resignation_abort_and_draw_agreement_end_with_their_reasons() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    game.offer_draw(Color::White, Timestamp(0)).unwrap();
    assert!(matches!(
        game.offer_draw(Color::Black, Timestamp(0)),
        Err(PlayError::DrawOfferPending)
    ));
    assert!(matches!(
        game.accept_draw(Color::White, Timestamp(0)),
        Err(PlayError::CannotAcceptOwnDrawOffer)
    ));
    game.accept_draw(Color::Black, Timestamp(0)).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::Draw(DrawReason::Agreement))
    );
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    assert!(matches!(
        game.accept_draw(Color::Black, Timestamp(0)),
        Err(PlayError::NoDrawOffer)
    ));
    game.resign(Color::Black, Timestamp(0)).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::WhiteWins(WinReason::Resignation))
    );
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    game.abort(Timestamp(0)).unwrap();
    assert_eq!(game.state(), &GameState::Over(GameResult::Aborted));
    assert_eq!(tag(&game, "Result").as_deref(), Some("*"));
    assert_eq!(tag(&game, "Termination").as_deref(), Some("Abandoned"));
}

#[tokio::test]
async fn an_opponents_move_declines_a_pending_draw_offer() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    game.offer_draw(Color::White, Timestamp(0)).unwrap();
    play(&mut game, "e2e4", Timestamp(0));
    play(&mut game, "e7e5", Timestamp(0));
    assert!(matches!(
        game.accept_draw(Color::White, Timestamp(0)),
        Err(PlayError::NoDrawOffer)
    ));
}

#[tokio::test]
async fn premoves_play_after_the_opponent_move_and_illegal_ones_are_reported() {
    let engine = FakeEngine::new();
    let (tx, rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(rx));
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 1_000)),
        human_side("Human", timed(60_000, 1_000)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    game.set_premove(uci("e7e5")).unwrap();
    assert_eq!(game.premove(), Some(uci("e7e5")));
    tx.send(Ok(search_end(Some(start_move("e2e4"))))).unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(100)).unwrap();
    assert_eq!(
        update.events,
        vec![
            GameEvent::MovePlayed {
                side: Color::White,
                mv: start_move("e2e4"),
                san: "e4".into(),
            },
            GameEvent::MovePlayed {
                side: Color::Black,
                mv: move_at(
                    "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                    "e7e5"
                ),
                san: "e5".into(),
            },
        ]
    );
    assert_eq!(game.premove(), None);
    assert_eq!(game.tree().main_line().count(), 3);
    assert_eq!(game.clock_times(Timestamp(100)).black, Some(Millis(61_000)));
    assert!(matches!(
        game.state(),
        GameState::EngineThinking {
            side: Color::White,
            paused: None
        }
    ));
    game.close().await;
}

#[tokio::test]
async fn an_illegal_premove_is_rejected_and_can_be_cancelled() {
    let engine = FakeEngine::new();
    let (tx, rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(rx));
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 1_000)),
        human_side("Human", timed(60_000, 1_000)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    game.set_premove(uci("d7d4")).unwrap();
    tx.send(Ok(search_end(Some(start_move("e2e4"))))).unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(100)).unwrap();
    assert_eq!(
        update.events,
        vec![
            GameEvent::MovePlayed {
                side: Color::White,
                mv: start_move("e2e4"),
                san: "e4".into(),
            },
            GameEvent::PremoveRejected {
                premove: uci("d7d4"),
            },
        ]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    assert!(matches!(game.cancel_premove(), Err(PlayError::NoPremove)));
    assert!(matches!(
        game.set_premove(UciMove::Null),
        Err(PlayError::InvalidPremove)
    ));
    game.close().await;
}

#[tokio::test]
async fn takeback_restores_position_tree_and_clocks() {
    let mut game = hvh_game(hvh_setup(timed(1_000, 100)), Timestamp(0)).await;
    play(&mut game, "e2e4", Timestamp(300));
    play(&mut game, "e7e5", Timestamp(500));
    assert_eq!(game.clock_times(Timestamp(500)).white, Some(Millis(800)));
    assert_eq!(game.clock_times(Timestamp(500)).black, Some(Millis(900)));
    let update = game.take_back(Takeback::Last, Timestamp(700)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MoveTakenBack { plies_removed: 1 }]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    assert_eq!(game.clock_times(Timestamp(700)).white, Some(Millis(800)));
    assert_eq!(game.clock_times(Timestamp(700)).black, Some(Millis(1_000)));
    assert_eq!(game.tree().main_line().count(), 2);
    let update = game.take_back(Takeback::ToPly(0), Timestamp(900)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MoveTakenBack { plies_removed: 1 }]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert_eq!(game.clock_times(Timestamp(900)).white, Some(Millis(1_000)));
    assert_eq!(game.tree().main_line().count(), 1);
    assert!(matches!(
        game.take_back(Takeback::Last, Timestamp(900)),
        Err(PlayError::NothingToTakeBack)
    ));
    assert!(matches!(
        game.take_back(Takeback::ToPly(0), Timestamp(900)),
        Err(PlayError::NothingToTakeBack)
    ));
}

#[tokio::test]
async fn takeback_reopens_a_finished_game_and_clears_result_tags() {
    let mut game = hvh_game(hvh_setup(timed(600_000, 0)), Timestamp(0)).await;
    for text in ["f2f3", "e7e5", "g2g4", "d8h4"] {
        play(&mut game, text, Timestamp(0));
    }
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Checkmate))
    );
    let update = game.take_back(Takeback::ToPly(2), Timestamp(100)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MoveTakenBack { plies_removed: 2 }]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert_eq!(tag(&game, "Result").as_deref(), Some("*"));
    assert_eq!(tag(&game, "Termination").as_deref(), None);
    assert_eq!(game.tree().main_line().count(), 3);
    assert!(matches!(
        game.take_back(Takeback::ToPly(9), Timestamp(100)),
        Err(PlayError::TakebackOutOfRange {
            target: 9,
            moves: 2,
            minimum: 0
        })
    ));
}

#[tokio::test]
async fn computer_sleep_does_not_overflow_the_clock() {
    let mut game = hvh_game(hvh_setup(timed(1_000, 0)), Timestamp(0)).await;
    game.tick(Timestamp(u64::MAX)).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Timeout))
    );
    let mut game = hvh_game(hvh_setup(timed(1_000, 0)), Timestamp(0)).await;
    game.make_move(start_move("e2e4"), Timestamp(u64::MAX))
        .unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Timeout))
    );
}

#[tokio::test]
async fn a_book_start_keeps_its_prefix_through_takeback() {
    let pgn = "[Event \"x\"]\n\n1. e4 e5 2. Nf3 1-0\n";
    let books = FakeBooks::with_text("book.pgn", pgn);
    let mut setup = hvh_setup(timed(60_000, 0));
    setup.start = StartChoice::OpeningBook;
    setup.book = Some(book_setup("book.pgn", 40));
    let mut game = TestGame::start(
        setup,
        deps(Arc::new(NoopLauncher), Arc::new(books), 3),
        Timestamp(0),
    )
    .await
    .unwrap();
    assert_eq!(game.tree().main_line().count(), 4);
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    assert!(matches!(
        game.take_back(Takeback::Last, Timestamp(0)),
        Err(PlayError::NothingToTakeBack)
    ));
    play(&mut game, "f8c5", Timestamp(10));
    assert_eq!(game.tree().main_line().count(), 5);
    let update = game.take_back(Takeback::Last, Timestamp(20)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MoveTakenBack { plies_removed: 1 }]
    );
    assert_eq!(game.tree().main_line().count(), 4);
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    play(&mut game, "a7a6", Timestamp(20));
    assert!(matches!(
        game.take_back(Takeback::ToPly(1), Timestamp(20)),
        Err(PlayError::TakebackOutOfRange {
            target: 1,
            moves: 4,
            minimum: 3
        })
    ));
    game.take_back(Takeback::Last, Timestamp(20)).unwrap();
    assert!(matches!(
        game.take_back(Takeback::ToPly(1), Timestamp(20)),
        Err(PlayError::NothingToTakeBack)
    ));
}

#[tokio::test]
async fn a_six_hundred_ply_game_is_recorded_and_can_be_taken_back() {
    let moves = long_game_moves(600);
    assert_eq!(moves.len(), 600);
    let mut game = hvh_game(hvh_setup(TimeControl::Unlimited), Timestamp(0)).await;
    for (index, mv) in moves.into_iter().enumerate() {
        if let Err(error) = game.make_move(mv, Timestamp(index as u64)) {
            panic!("ply {index}: {error:?} state {:?}", game.state());
        }
    }
    assert!(matches!(game.state(), GameState::WhoseTurn(_)));
    assert_eq!(game.tree().main_line().count(), 601);
    let update = game.take_back(Takeback::Last, Timestamp(600)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MoveTakenBack { plies_removed: 1 }]
    );
    assert_eq!(game.tree().main_line().count(), 600);
}

#[tokio::test]
async fn premove_can_deliver_checkmate_and_stop_the_game() {
    let fen = "rnbqkbnr/pppp1ppp/8/4p3/6P1/5P2/PPPPP2P/RNBQKBNR w KQkq - 0 1";
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(move_at(
        fen, "a2a3",
    ))))));
    let mut setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    setup.start = StartChoice::Fen(fen.into());
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    game.set_premove(uci("d8h4")).unwrap();
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(100)).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Checkmate))
    );
    assert_eq!(game.tree().main_line().count(), 3);
    game.close().await;
}

#[tokio::test]
async fn premove_timeout_wins_for_the_side_that_moved() {
    let engine = FakeEngine::new();
    let (tx, rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(rx));
    let setup = game_setup(
        engine_side("Engine", Strength::Depth(5), timed(1_000, 0)),
        human_side("Human", timed(0, 1)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    game.set_premove(uci("e7e5")).unwrap();
    tx.send(Ok(search_end(Some(start_move("e2e4"))))).unwrap();
    let event = game.next_background().await.unwrap();
    let update = game.apply_background(event, Timestamp(100)).unwrap();
    assert_eq!(
        update.events,
        vec![
            GameEvent::MovePlayed {
                side: Color::White,
                mv: start_move("e2e4"),
                san: "e4".into(),
            },
            GameEvent::GameOver {
                result: GameResult::WhiteWins(WinReason::Timeout),
            },
        ]
    );
    assert_eq!(game.tree().main_line().count(), 2);
    game.close().await;
}

#[tokio::test]
async fn clock_press_from_the_wrong_side_is_a_typed_error() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    game.core.clock = ChessClock::start(
        TimeControl::Unlimited,
        TimeControl::Unlimited,
        Color::Black,
        Timestamp(0),
    )
    .unwrap();
    assert!(matches!(
        game.make_move(start_move("e2e4"), Timestamp(10)),
        Err(PlayError::Clock(ClockError::NotThisSidesTurn { .. }))
    ));
}

#[tokio::test]
async fn a_claim_without_a_claimable_draw_is_rejected() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    assert!(matches!(
        game.claim_draw(Color::White, Timestamp(0)),
        Err(PlayError::DrawNotClaimable)
    ));
    game.resign(Color::White, Timestamp(0)).unwrap();
    assert_eq!(game.claimable_draw(), None);
}

#[tokio::test]
async fn invalid_core_setup_and_prefix_moves_are_reported() {
    use super::super::create_start;
    use super::super::resolve_setup::{ResolvedSetup, StartContent};
    use super::super::run_game::GameCore;
    let resolved = ResolvedSetup {
        white: human_side("White", TimeControl::Timed(Vec::new())),
        black: human_side("Black", timed(60_000, 0)),
        date: "2026.12.30".into(),
        start: StartChoice::Standard,
        book: None,
        colours: ColourChoice::FirstWhite,
        first_was_white: true,
        turns_board: false,
    };
    assert!(matches!(
        GameCore::new(
            resolved,
            StartContent {
                start: StartPosition::standard(),
                moves: Vec::new()
            }
        ),
        Err(PlayError::Setup(SetupError {
            field: SetupField::FirstClock,
            problem: SetupProblem::InvalidClock(_)
        }))
    ));
    let illegal = Move::Normal {
        role: shakmaty::Role::Pawn,
        from: shakmaty::Square::E2,
        capture: None,
        to: shakmaty::Square::E5,
        promotion: None,
    };
    let resolved = ResolvedSetup {
        white: human_side("White", timed(60_000, 0)),
        black: human_side("Black", timed(60_000, 0)),
        date: "2026.12.30".into(),
        start: StartChoice::Standard,
        book: None,
        colours: ColourChoice::FirstWhite,
        first_was_white: true,
        turns_board: false,
    };
    let content = StartContent {
        start: create_start::build_start(&StartChoice::Standard)
            .unwrap()
            .start,
        moves: vec![illegal],
    };
    assert!(matches!(
        GameCore::new(resolved, content),
        Err(PlayError::History)
    ));
}

#[tokio::test]
async fn begin_with_an_invalid_clock_is_a_setup_error() {
    let setup = hvh_setup(timed(60_000, 0));
    let mut game = TestGame::prepare(
        setup,
        PlayDeps::new(
            Arc::new(NoopLauncher),
            Arc::new(FakeBooks::default()),
            tokio::runtime::Handle::current(),
            RandomSource::seeded(7),
        ),
    )
    .await
    .unwrap();
    game.core.setup.white.clock = TimeControl::Timed(Vec::new());
    assert!(matches!(
        game.begin(Timestamp(0)),
        Err(PlayError::Setup(SetupError {
            field: SetupField::FirstClock,
            problem: SetupProblem::InvalidClock(_)
        }))
    ));
}

#[tokio::test]
async fn human_black_takeback_against_a_white_engine_removes_one_ply() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(start_move(
        "e2e4",
    ))))));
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
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(100)).unwrap();
    play(&mut game, "e7e5", Timestamp(200));
    engine.wait_searches(2).await;
    let update = game.take_back(Takeback::Last, Timestamp(300)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MoveTakenBack { plies_removed: 1 }]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    assert_eq!(game.tree().main_line().count(), 2);
    game.close().await;
}

#[tokio::test]
async fn corrupted_history_makes_takeback_report_history_error() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    play(&mut game, "e2e4", Timestamp(0));
    play(&mut game, "e7e5", Timestamp(0));
    game.core.moves[0].mv = Move::Normal {
        role: shakmaty::Role::Pawn,
        from: shakmaty::Square::E2,
        capture: None,
        to: shakmaty::Square::E5,
        promotion: None,
    };
    assert!(matches!(
        game.take_back(Takeback::ToPly(1), Timestamp(10)),
        Err(PlayError::History)
    ));
}

#[tokio::test]
async fn premove_is_refused_on_own_turn_hvh_and_engine_vs_engine() {
    let mut hvh = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    assert!(hvh.set_premove(uci("e7e5")).is_err());
    let own_engine = FakeEngine::new();
    let mut own_turn = TestGame::start(
        game_setup(
            human_side("Human", timed(60_000, 0)),
            engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        ),
        engine_deps(&own_engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    assert!(own_turn.set_premove(uci("e2e4")).is_err());
    own_turn.close().await;
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
    let game = TestGame::start(
        game_setup(
            engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
            engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        ),
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let mut game = game;
    assert!(game.set_premove(uci("e2e4")).is_err());
}

#[tokio::test]
async fn finished_game_freezes_the_clock() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    game.tick(Timestamp(5_000)).unwrap();
    game.resign(Color::White, Timestamp(5_000)).unwrap();
    assert_eq!(
        game.clock_times(Timestamp(5_000)),
        game.clock_times(Timestamp(50_000))
    );
}

#[tokio::test]
async fn draw_offer_survives_the_offerers_own_move() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    game.offer_draw(Color::White, Timestamp(0)).unwrap();
    play(&mut game, "e2e4", Timestamp(10));
    game.accept_draw(Color::Black, Timestamp(0)).unwrap();
}

#[tokio::test]
async fn draw_offer_against_an_engine_is_refused() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
    let mut game = TestGame::start(
        game_setup(
            human_side("Human", timed(60_000, 0)),
            engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
        ),
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    assert!(game.offer_draw(Color::White, Timestamp(0)).is_err());
    assert!(game.offer_draw(Color::Black, Timestamp(0)).is_err());
    game.close().await;
}

#[tokio::test]
async fn takeback_last_needs_a_person_move_against_an_engine() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(start_move(
        "e2e4",
    ))))));
    let game = TestGame::start(
        game_setup(
            engine_side("Engine", Strength::Depth(5), timed(60_000, 0)),
            human_side("Human", timed(60_000, 0)),
        ),
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let mut game = game;
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(10)).unwrap();
    assert!(matches!(
        game.take_back(Takeback::Last, Timestamp(20)),
        Err(PlayError::NothingToTakeBack)
    ));
    game.close().await;
}

#[tokio::test]
async fn actions_after_the_flag_fell_end_in_timeout() {
    let mut offer = hvh_game(hvh_setup(timed(1_000, 0)), Timestamp(0)).await;
    let update = offer.offer_draw(Color::White, Timestamp(1_000)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::GameOver {
            result: GameResult::BlackWins(WinReason::Timeout)
        }]
    );
    let mut resign = hvh_game(hvh_setup(timed(1_000, 0)), Timestamp(0)).await;
    resign.resign(Color::White, Timestamp(1_000)).unwrap();
    assert_eq!(
        resign.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Timeout))
    );
    let mut abort = hvh_game(hvh_setup(timed(1_000, 0)), Timestamp(0)).await;
    abort.abort(Timestamp(1_000)).unwrap();
    assert_eq!(
        abort.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Timeout))
    );
    let mut accept = hvh_game(hvh_setup(timed(1_000, 0)), Timestamp(0)).await;
    accept.offer_draw(Color::White, Timestamp(0)).unwrap();
    accept.accept_draw(Color::Black, Timestamp(1_000)).unwrap();
    assert_eq!(
        accept.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Timeout))
    );
    let mut claim = hvh_game(hvh_setup(timed(1_000, 0)), Timestamp(0)).await;
    claim.claim_draw(Color::White, Timestamp(1_000)).unwrap();
    assert_eq!(
        claim.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Timeout))
    );
}

#[tokio::test]
async fn black_takeback_removes_the_person_move_and_engine_answer() {
    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(start_move(
        "e2e4",
    ))))));
    let nf3 = move_at(
        "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
        "g1f3",
    );
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(nf3)))));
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
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(10)).unwrap();
    play(&mut game, "e7e5", Timestamp(20));
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(30)).unwrap();
    assert_eq!(game.tree().main_line().count(), 4);
    let update = game.take_back(Takeback::Last, Timestamp(40)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MoveTakenBack { plies_removed: 2 }]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    assert_eq!(game.tree().main_line().count(), 2);
    game.close().await;
}

#[tokio::test]
async fn white_takeback_removes_the_person_move_and_engine_answer() {
    let engine = FakeEngine::new();
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(move_at(
        after_e4, "e7e5",
    ))))));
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
    play(&mut game, "e2e4", Timestamp(10));
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(20)).unwrap();
    assert_eq!(game.tree().main_line().count(), 3);
    let update = game.take_back(Takeback::Last, Timestamp(30)).unwrap();
    assert_eq!(
        update.events,
        vec![GameEvent::MoveTakenBack { plies_removed: 2 }]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert_eq!(game.tree().main_line().count(), 1);
    game.close().await;
}

#[tokio::test]
async fn draw_and_resign_helpers_cover_pending_and_finished_states() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    assert_eq!(game.draw_offer(), None);
    assert!(matches!(
        game.accept_draw_now(Timestamp(0)),
        Err(PlayError::NoDrawOffer)
    ));
    game.offer_draw_now(Timestamp(0)).unwrap();
    assert_eq!(game.draw_offer(), Some(Color::White));
    game.accept_draw_now(Timestamp(0)).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::Draw(DrawReason::Agreement))
    );
    assert!(matches!(
        game.resign_now(Timestamp(0)),
        Err(PlayError::GameOver)
    ));
    let mut setup = hvh_setup(timed(600_000, 0));
    setup.start = StartChoice::Fen("4k3/8/8/8/8/8/8/4KR2 w - - 99 1".into());
    let mut game = hvh_game(setup, Timestamp(0)).await;
    game.make_move(
        move_at("4k3/8/8/8/8/8/8/4KR2 w - - 99 1", "f1f2"),
        Timestamp(0),
    )
    .unwrap();
    game.claim_draw_now(Timestamp(0)).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::Draw(DrawReason::FiftyMoveRule))
    );
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    game.resign_now(Timestamp(0)).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::BlackWins(WinReason::Resignation))
    );
    let setup = hvh_setup(timed(60_000, 0));
    let mut prepared = TestGame::prepare(
        setup,
        PlayDeps::new(
            Arc::new(NoopLauncher),
            Arc::new(FakeBooks::default()),
            tokio::runtime::Handle::current(),
            RandomSource::seeded(7),
        ),
    )
    .await
    .unwrap();
    assert!(matches!(
        prepared.resign_now(Timestamp(0)),
        Err(PlayError::NotStarted)
    ));
    prepared.close().await;
}
