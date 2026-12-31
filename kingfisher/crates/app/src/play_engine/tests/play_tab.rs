//! Tests for play tab.

use super::*;
use crate::edit_game::Orientation;
use crate::restore_session::ActivityGame;

#[test]
fn play_tab_defaults_to_first_engine_or_two_people_without_engines() {
    let tab = PlayTab::new(PlaySettings::default(), engine_choices());
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    assert!(matches!(view.form.first.player, PlayerForm::Person));
    let PlayerForm::Engine { binary, .. } = &view.form.second.player else {
        panic!("default opponent engine expected");
    };
    assert_eq!(binary, &Some(EngineBinary::new("/opt/stockfish")));
    assert!(view.problems.is_empty());

    let tab = PlayTab::new(PlaySettings::default(), Vec::new());
    let snapshot = tab.snapshot(Timestamp(0));
    let PlayScreen::Setup(view) = snapshot.screen else {
        panic!("setup expected");
    };
    assert_eq!(view.form.first.player, PlayerForm::Person);
    assert_eq!(view.form.second.player, PlayerForm::Person);
    assert!(snapshot.engines.is_empty());

    let store = MemoryStore::new();
    let mut stored = PlaySettings::default();
    stored.first.name = "Alice".into();
    stored.second.name = "Bob".into();
    stored.save(&store).unwrap();
    let (tab, replaced) = PlayTab::load(&store, engine_choices());
    assert!(replaced.is_empty());
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    assert_eq!(view.form.second.player, PlayerForm::Person);
    assert_eq!(view.form.second.name, "Bob");
}

#[test]
fn installed_engine_validation_and_engine_names_are_owned_by_the_app() {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::SetSideName(SideSlot::First, String::new()));
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/missing")),
    });
    assert_eq!(
        form.problems_with(&engine_choices()),
        vec![SetupError::new(
            SetupField::FirstPlayer,
            SetupProblem::EngineNotInstalled
        )]
    );
    assert_eq!(
        form.setup_for("2026.12.30".into(), &engine_choices())
            .unwrap_err()[0]
            .problem,
        SetupProblem::EngineNotInstalled
    );
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: None,
    });
    assert_eq!(
        form.problems().as_slice(),
        [SetupError::new(
            SetupField::FirstPlayer,
            SetupProblem::EmptyEnginePath
        )]
    );
    let mut choices = engine_choices();
    choices[0].name = "  ".into();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/opt/my-engine")),
    });
    choices[0].binary = EngineBinary::new("/opt/my-engine");
    let setup = form.setup_for("2026.12.30".into(), &choices).unwrap();
    assert_eq!(setup.first.name, "my-engine");
    choices[0].name = "Stockfish".into();
    choices[0].binary = EngineBinary::new("/opt/stockfish");
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/opt/stockfish")),
    });
    let setup = form.setup_for("2026.12.30".into(), &choices).unwrap();
    assert_eq!(setup.first.name, "Stockfish");
}

#[tokio::test]
async fn empty_player_names_are_allowed_and_pgn_uses_question_marks() {
    let mut setup = hvh_setup(timed(60_000, 0));
    setup.first.name.clear();
    setup.second.name = "   ".into();
    assert!(setup.validate().is_ok());
    let mut game = hvh_game(setup, Timestamp(0)).await;
    let snap = game.snapshot(Timestamp(0), false);
    assert!(snap.white.name.is_empty());
    assert!(snap.black.name.trim().is_empty());
    play(&mut game, "e2e4", Timestamp(0));
    play(&mut game, "e7e5", Timestamp(0));
    assert_eq!(tag(&game, "White").as_deref(), Some("?"));
    assert_eq!(tag(&game, "Black").as_deref(), Some("?"));
    game.close().await;
}

#[tokio::test]
async fn play_tab_owns_start_snapshot_background_tick_rematch_and_close() {
    let mut settings = PlaySettings::default();
    settings.first.clock = ClockSetting::Timed {
        initial_millis: 60_000,
        increment_millis: 0,
    };
    settings.second.clock = settings.first.clock;
    let mut tab = PlayTab::new(settings, Vec::new());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    assert_eq!(tab.snapshot(Timestamp(0)).screen, PlayScreen::Starting);
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let (game, events) =
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
            .await
            .unwrap();
    let finished = tab.finish_start(
        start.session,
        Ok(StartedGame { game, events }),
        Timestamp(0),
    );
    assert!(finished.accepted);
    assert!(finished.close.is_none());
    assert!(tab.take_events().is_some());
    assert!(tab.take_events().is_none());

    let mv = start_move("e2e4");
    tab.apply(&PlayAction::PlayMove(mv), Timestamp(100), "2026.12.30")
        .unwrap();
    let PlayScreen::Game(snap) = tab.snapshot(Timestamp(200)).screen else {
        panic!("game expected");
    };
    assert_eq!(snap.moves.len(), 1);
    assert_eq!(snap.moves[0].san, "e4");
    let before = tab.snapshot(Timestamp(200));
    let effects = tab
        .apply(&PlayAction::Tick, Timestamp(1_100), "2026.12.30")
        .unwrap();
    assert!(effects.start.is_none());
    let PlayScreen::Game(after_tick) = tab.snapshot(Timestamp(1_100)).screen else {
        panic!("game expected");
    };
    assert!(std::sync::Arc::ptr_eq(
        &before_game(&before).moves,
        &after_tick.moves
    ));
    tab.apply(&PlayAction::Flip, Timestamp(1_100), "2026.12.30")
        .unwrap();
    let PlayScreen::Game(flipped) = tab.snapshot(Timestamp(1_100)).screen else {
        panic!("game expected");
    };
    assert_eq!(flipped.bottom, Color::Black);
    tab.apply(&PlayAction::Resign, Timestamp(1_100), "2026.12.30")
        .unwrap();
    let effects = tab
        .apply(&PlayAction::PlayAgain, Timestamp(1_100), "2026.12.31")
        .unwrap();
    assert!(effects.close_game.is_some());
    let next = effects.start.expect("rematch start");
    assert_ne!(next.session, start.session);
    assert_eq!(next.setup.date, "2026.12.31");
    let effects = tab
        .apply(&PlayAction::CancelStart, Timestamp(1_200), "2026.12.31")
        .unwrap();
    assert!(effects.cancel_start);
    if let Some(old) = effects.close_game {
        old.close().await;
    }
    let finished = tab.finish_start(
        next.session,
        Err(PlayError::StartCancelled),
        Timestamp(1_200),
    );
    assert!(!finished.accepted);
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(1_200)).screen else {
        panic!("setup expected");
    };
    assert!(view.failure.is_none());
    tab.close().await;
}

#[tokio::test]
async fn cancelling_start_returns_to_form_and_stops_slow_launcher() {
    let mut tab = PlayTab::new(PlaySettings::default(), engine_choices());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let active = Arc::new(AtomicUsize::new(0));
    let launcher = Arc::new(SlowLauncher {
        active: Arc::clone(&active),
    });
    let deps = PlayDeps::new(
        launcher,
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let job = tokio::spawn(async move {
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel).await
    });
    wait_active(&active, 1).await;
    let effects = tab
        .apply(&PlayAction::CancelStart, Timestamp(0), "2026.12.30")
        .unwrap();
    assert!(effects.cancel_start);
    let result = tokio::time::timeout(std::time::Duration::from_secs(5), job)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(result, Err(PlayError::StartCancelled)));
    assert_eq!(active.load(Ordering::SeqCst), 0);
    let started = result.map(|(game, events)| StartedGame { game, events });
    let finished = tab.finish_start(start.session, started, Timestamp(0));
    assert!(!finished.accepted);
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    assert!(view.failure.is_none());
}

#[tokio::test]
async fn closing_tab_while_starting_stops_slow_launcher() {
    let mut tab = PlayTab::new(PlaySettings::default(), engine_choices());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let active = Arc::new(AtomicUsize::new(0));
    let launcher = Arc::new(SlowLauncher {
        active: Arc::clone(&active),
    });
    let deps = PlayDeps::new(
        launcher,
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let job = tokio::spawn(async move {
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel).await
    });
    wait_active(&active, 1).await;
    tab.close().await;
    let result = tokio::time::timeout(std::time::Duration::from_secs(5), job)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(result, Err(PlayError::StartCancelled)));
    assert_eq!(active.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn play_tab_loads_settings_updates_engines_and_finishes_cancelled_or_stale_starts() {
    let mut broken = PlayTab::new(PlaySettings::default(), Vec::new());
    assert!(broken.take_events().is_none());
    broken
        .apply(
            &PlayAction::EditSetup(SetupEdit::UseEngine {
                side: SideSlot::First,
                binary: None,
            }),
            Timestamp(0),
            "2026.12.30",
        )
        .unwrap();
    let failed = broken
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    assert!(failed.start.is_none());
    broken
        .apply(
            &PlayAction::EditSetup(SetupEdit::UsePerson(SideSlot::First)),
            Timestamp(0),
            "2026.12.30",
        )
        .unwrap();
    let PlayScreen::Setup(broken_view) = broken.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    assert!(broken_view.failure.is_none());
    let store = MemoryStore::new();
    let (mut tab, replaced) = PlayTab::load(&store, engine_choices());
    assert!(replaced.is_empty());
    assert_eq!(
        tab.remembered_settings().first.name,
        tab.remembered_settings().first.name
    );
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    assert!(matches!(view.form.second.player, PlayerForm::Engine { .. }));
    tab.set_engines(Vec::new());
    assert!(tab.snapshot(Timestamp(0)).engines.is_empty());
    tab.apply(
        &PlayAction::EditSetup(SetupEdit::UsePerson(SideSlot::Second)),
        Timestamp(0),
        "2026.12.30",
    )
    .unwrap();
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let finished = tab.finish_start(start.session, Err(PlayError::StartCancelled), Timestamp(0));
    assert!(!finished.accepted);
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    assert!(view.failure.is_none());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let (game, events) =
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
            .await
            .unwrap();
    let stale = tab.finish_start(
        PlaySessionId::new(99),
        Ok(StartedGame { game, events }),
        Timestamp(0),
    );
    assert!(!stale.accepted);
    let stale_game = stale.close.expect("stale game is closed");
    stale_game.close().await;
    let stale_err = tab.finish_start(
        PlaySessionId::new(99),
        Err(PlayError::GameOver),
        Timestamp(0),
    );
    assert!(stale_err.close.is_none());
    assert!(matches!(
        tab.snapshot(Timestamp(0)).screen,
        PlayScreen::Starting
    ));
    tab.close().await;
}

#[tokio::test]
async fn play_tab_applies_game_actions_background_events_and_errors() {
    let mut settings = PlaySettings::default();
    settings.first.clock = ClockSetting::Timed {
        initial_millis: 600_000,
        increment_millis: 0,
    };
    settings.second.clock = settings.first.clock;
    let mut tab = PlayTab::new(settings.clone(), Vec::new());
    let uci = uci("e2e4");
    assert!(
        tab.apply(
            &PlayAction::PlayMove(start_move("e2e4")),
            Timestamp(0),
            "2026.12.30"
        )
        .is_ok()
    );
    assert!(tab.remembered_settings().first.clock == settings.first.clock);
    assert!(
        tab.apply(&PlayAction::PlayAgain, Timestamp(0), "2026.12.30")
            .is_ok()
    );
    let dummy_event = BackgroundEvent::Engine(EngineReply {
        side: Color::White,
        token: super::super::describe_game::SearchToken::new(1),
        result: Err(EngineError::Silent),
    });
    tab.apply_background(PlaySessionId::new(0), dummy_event, Timestamp(0))
        .unwrap();
    tab.apply_background(
        PlaySessionId::new(99),
        BackgroundEvent::Engine(EngineReply {
            side: Color::White,
            token: super::super::describe_game::SearchToken::new(1),
            result: Err(EngineError::Silent),
        }),
        Timestamp(0),
    )
    .unwrap();
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let (game, events) =
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
            .await
            .unwrap();
    let finished = tab.finish_start(
        start.session,
        Ok(StartedGame { game, events }),
        Timestamp(0),
    );
    assert!(finished.accepted);
    assert!(
        tab.apply(&PlayAction::PlayAgain, Timestamp(100), "2026.12.30")
            .unwrap()
            .start
            .is_none()
    );
    tab.apply(&PlayAction::Flip, Timestamp(100), "2026.12.30")
        .unwrap();
    tab.apply(
        &PlayAction::EditSetup(SetupEdit::SwapSides),
        Timestamp(100),
        "2026.12.30",
    )
    .unwrap();
    tab.apply(&PlayAction::StartGame, Timestamp(100), "2026.12.30")
        .unwrap();
    assert!(
        !tab.apply(&PlayAction::CancelStart, Timestamp(100), "2026.12.30")
            .unwrap()
            .cancel_start
    );
    assert!(
        tab.apply(&PlayAction::QueuePremove(uci), Timestamp(100), "2026.12.30")
            .is_err()
    );
    assert!(
        tab.apply(&PlayAction::CancelPremove, Timestamp(100), "2026.12.30")
            .is_err()
    );
    tab.apply(
        &PlayAction::PlayMove(start_move("e2e4")),
        Timestamp(100),
        "2026.12.30",
    )
    .unwrap();
    tab.apply(
        &PlayAction::PlayMove(move_at(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
            "e7e5",
        )),
        Timestamp(200),
        "2026.12.30",
    )
    .unwrap();
    tab.apply(&PlayAction::TakeBack, Timestamp(300), "2026.12.30")
        .unwrap();
    assert!(
        tab.apply_background(
            start.session,
            BackgroundEvent::Engine(EngineReply {
                side: Color::White,
                token: super::super::describe_game::SearchToken::new(1),
                result: Err(EngineError::Silent),
            }),
            Timestamp(400),
        )
        .is_err()
    );
    tab.apply(&PlayAction::OfferDraw, Timestamp(400), "2026.12.30")
        .unwrap();
    assert!(
        tab.apply(&PlayAction::AcceptDraw, Timestamp(500), "2026.12.30")
            .is_ok()
    );
    let PlayScreen::Game(game) = tab.snapshot(Timestamp(500)).screen else {
        panic!("game expected");
    };
    assert_eq!(
        game.state,
        GameState::Over(GameResult::Draw(DrawReason::Agreement))
    );
    tab.close().await;

    let mut setup = hvh_setup(timed(600_000, 0));
    setup.start = StartChoice::Fen("4k3/8/8/8/8/8/8/4KR2 w - - 99 1".into());
    let timed_clock = ClockSetting::Timed {
        initial_millis: 600_000,
        increment_millis: 0,
    };
    let settings = PlaySettings {
        start: setup.start.clone(),
        first: SideSettings {
            clock: timed_clock,
            ..SideSettings::default()
        },
        second: SideSettings {
            clock: timed_clock,
            ..SideSettings::default()
        },
        ..PlaySettings::default()
    };
    let mut tab = PlayTab::new(settings, Vec::new());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let (game, events) =
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
            .await
            .unwrap();
    tab.finish_start(
        start.session,
        Ok(StartedGame { game, events }),
        Timestamp(0),
    );
    tab.apply(
        &PlayAction::PlayMove(move_at("4k3/8/8/8/8/8/8/4KR2 w - - 99 1", "f1f2")),
        Timestamp(100),
        "2026.12.30",
    )
    .unwrap();
    tab.apply(&PlayAction::ClaimDraw, Timestamp(200), "2026.12.30")
        .unwrap();
    let PlayScreen::Game(game) = tab.snapshot(Timestamp(200)).screen else {
        panic!("game expected");
    };
    assert_eq!(
        game.state,
        GameState::Over(GameResult::Draw(DrawReason::FiftyMoveRule))
    );
    tab.close().await;

    let engine = FakeEngine::new();
    engine.push_search(FakeSearch::Immediate(Err(EngineError::Silent)));
    let mut settings = PlaySettings::default();
    settings.first.clock = ClockSetting::Timed {
        initial_millis: 60_000,
        increment_millis: 0,
    };
    settings.second.clock = settings.first.clock;
    settings.first.player = PlayerSetting::Engine {
        binary: EngineBinary::new("/engine"),
        options: Vec::new(),
        strength: StrengthSetting::Depth(1),
    };
    let mut tab = PlayTab::new(
        settings,
        vec![EngineChoice {
            name: "Engine".into(),
            binary: EngineBinary::new("/engine"),
        }],
    );
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let deps = engine_deps(&engine, Arc::new(FakeBooks::default()), 7);
    let (game, events) =
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
            .await
            .unwrap();
    tab.finish_start(
        start.session,
        Ok(StartedGame { game, events }),
        Timestamp(0),
    );
    tab.apply_background(
        PlaySessionId::new(1),
        BackgroundEvent::Engine(EngineReply {
            side: Color::White,
            token: super::super::describe_game::SearchToken::new(999),
            result: Err(EngineError::Silent),
        }),
        Timestamp(500),
    )
    .unwrap();
    let mut events = tab.take_events().unwrap();
    let event = next_event(&mut events).await.unwrap();
    tab.apply_background(start.session, event, Timestamp(100))
        .unwrap();
    let PlayScreen::Game(game) = tab.snapshot(Timestamp(100)).screen else {
        panic!("game expected");
    };
    assert!(matches!(
        game.state,
        GameState::EngineThinking {
            paused: Some(EngineFailure::Engine(EngineError::Silent)),
            ..
        }
    ));
    tab.apply(
        &PlayAction::ResolveFailure(EngineFailureChoice::End),
        Timestamp(200),
        "2026.12.30",
    )
    .unwrap();
    let PlayScreen::Game(game) = tab.snapshot(Timestamp(200)).screen else {
        panic!("game expected");
    };
    assert!(matches!(game.state, GameState::Over(_)));
    tab.close().await;

    let mut settings = PlaySettings::default();
    settings.first.clock = ClockSetting::Timed {
        initial_millis: 60_000,
        increment_millis: 0,
    };
    settings.second.clock = settings.first.clock;
    let mut tab = PlayTab::new(settings, Vec::new());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let (game, events) =
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
            .await
            .unwrap();
    tab.finish_start(
        start.session,
        Ok(StartedGame { game, events }),
        Timestamp(0),
    );
    tab.apply(&PlayAction::Abort, Timestamp(100), "2026.12.30")
        .unwrap();
    let PlayScreen::Game(game) = tab.snapshot(Timestamp(100)).screen else {
        panic!("game expected");
    };
    assert_eq!(game.state, GameState::Over(GameResult::Aborted));
    tab.close().await;
}

#[tokio::test]
async fn finished_game_is_handed_over_before_rematch_and_running_close_asks() {
    let mut settings = PlaySettings::default();
    settings.first.name = "Alice".into();
    settings.second.name = "Bob".into();
    settings.first.clock = ClockSetting::Timed {
        initial_millis: 60_000,
        increment_millis: 1_000,
    };
    settings.second.clock = settings.first.clock;
    let mut tab = PlayTab::new(settings, Vec::new());
    assert_eq!(tab.closing(), PlayClosing::Ready);
    assert_eq!(tab.end(), PlayClosing::Ready);
    assert!(tab.unfinished_game().is_none());
    assert!(tab.is_idle());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    assert_eq!(tab.closing(), PlayClosing::Ready);
    assert_eq!(tab.end(), PlayClosing::Ready);
    assert!(tab.unfinished_game().is_none());
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let (game, events) =
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
            .await
            .unwrap();
    let finished = tab.finish_start(
        start.session,
        Ok(StartedGame { game, events }),
        Timestamp(0),
    );
    assert!(finished.accepted);
    assert!(!tab.is_idle());
    assert_eq!(tab.closing(), PlayClosing::Ready);
    assert_eq!(tab.end(), PlayClosing::Ready);
    assert!(tab.unfinished_game().is_none());
    tab.apply(
        &PlayAction::PlayMove(start_move("e2e4")),
        Timestamp(1_000),
        "2026.12.30",
    )
    .unwrap();
    let running = tab.unfinished_game().expect("running game has moves");
    assert_eq!(running.orientation, Orientation::White);
    assert!(running.pgn.contains("e4"), "{}", running.pgn);
    assert_eq!(tab.closing(), PlayClosing::AskRunning);
    let ended = match tab.end() {
        PlayClosing::HandOver(tree) => *tree,
        other => panic!("expected handover, got {other:?}"),
    };
    let tags = ended.tags();
    let white = tags
        .iter()
        .find(|tag| tag.name == "White")
        .map(|tag| tag.value.as_str());
    assert_eq!(white, Some("Alice"));
    tab.apply(
        &PlayAction::PlayMove(move_at(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
            "e7e5",
        )),
        Timestamp(2_000),
        "2026.12.30",
    )
    .unwrap();
    tab.apply(&PlayAction::Resign, Timestamp(3_000), "2026.12.30")
        .unwrap();
    let tree = match tab.closing() {
        PlayClosing::HandOver(tree) => *tree,
        other => panic!("expected handover, got {other:?}"),
    };
    assert_eq!(
        tab.unfinished_game(),
        Some(ActivityGame::from_tree(tree.clone(), Orientation::White))
    );
    assert_eq!(tab.end(), tab.closing());
    let tags = tree.tags();
    let tag = |name: &str| {
        tags.iter()
            .find(|tag| tag.name == name)
            .map(|tag| tag.value.as_str())
    };
    assert_eq!(tag("White"), Some("Alice"));
    assert_eq!(tag("Black"), Some("Bob"));
    assert_eq!(tag("Result"), Some("0-1"));
    assert_eq!(tag("TimeControl"), Some("60+1"));
    assert_eq!(tag("Termination"), Some("Normal"));
    assert_eq!(
        tree.outcome(),
        kingfisher_domain::game_tree::Outcome::BlackWins
    );
    let first = tree.main_line().nth(1).expect("a move");
    let node = tree.node(first).expect("move node");
    assert!(
        node.comments().iter().any(|text| text.contains("[%clk")),
        "{:?}",
        node.comments()
    );
    assert!(tree.main_line().count() >= 3);
    let effects = tab
        .apply(&PlayAction::PlayAgain, Timestamp(4_000), "2026.12.31")
        .unwrap();
    let handed = effects.hand_over.expect("handed over tree");
    assert_eq!(handed, tree);
    assert!(effects.start.is_some());
    assert_eq!(tab.closing(), PlayClosing::Ready);
    assert_eq!(tab.end(), PlayClosing::Ready);
    assert!(tab.unfinished_game().is_none());
    if let Some(old) = effects.close_game {
        old.close().await;
    }
    tab.close().await;
}

#[tokio::test]
async fn play_tab_reports_changed_settings_and_applies_tick_and_takeback() {
    let mut settings = PlaySettings::default();
    settings.first.clock = ClockSetting::Timed {
        initial_millis: 60_000,
        increment_millis: 0,
    };
    settings.second.clock = settings.first.clock;
    let mut tab = PlayTab::new(settings, Vec::new());
    let unchanged = tab
        .apply(
            &PlayAction::EditSetup(SetupEdit::SetSideName(SideSlot::First, String::new())),
            Timestamp(0),
            "2026.12.30",
        )
        .unwrap();
    assert!(unchanged.settings.is_none());
    let changed = tab
        .apply(
            &PlayAction::EditSetup(SetupEdit::SetSideName(SideSlot::First, "Alice".into())),
            Timestamp(0),
            "2026.12.30",
        )
        .unwrap();
    assert_eq!(
        changed.settings.expect("changed settings").first.name,
        "Alice"
    );
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let (game, events) =
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
            .await
            .unwrap();
    tab.finish_start(
        start.session,
        Ok(StartedGame { game, events }),
        Timestamp(0),
    );
    tab.apply(
        &PlayAction::PlayMove(start_move("e2e4")),
        Timestamp(1_000),
        "2026.12.30",
    )
    .unwrap();
    tab.apply(
        &PlayAction::PlayMove(move_at(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 1 1",
            "e7e5",
        )),
        Timestamp(2_000),
        "2026.12.30",
    )
    .unwrap();
    tab.apply(&PlayAction::Tick, Timestamp(3_500), "2026.12.30")
        .unwrap();
    let PlayScreen::Game(game) = tab.snapshot(Timestamp(3_500)).screen else {
        panic!("game expected");
    };
    assert_eq!(
        game.white_clock.as_ref().map(|clock| clock.remaining),
        Some(Millis(57_500))
    );
    assert_eq!(game.moves.len(), 2);
    tab.apply(&PlayAction::TakeBack, Timestamp(3_500), "2026.12.30")
        .unwrap();
    let PlayScreen::Game(game) = tab.snapshot(Timestamp(3_500)).screen else {
        panic!("game expected");
    };
    assert_eq!(game.moves.len(), 1);
    assert_eq!(game.resign_side, Some(Color::Black));
    tab.close().await;
}

#[tokio::test]
async fn play_tab_tick_ends_the_game_when_the_flag_falls() {
    let mut settings = PlaySettings::default();
    settings.first.clock = ClockSetting::Timed {
        initial_millis: 60_000,
        increment_millis: 0,
    };
    settings.second.clock = settings.first.clock;
    let mut tab = PlayTab::new(settings, Vec::new());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let (game, events) =
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
            .await
            .unwrap();
    tab.finish_start(
        start.session,
        Ok(StartedGame { game, events }),
        Timestamp(0),
    );
    tab.apply(&PlayAction::Tick, Timestamp(60_001), "2026.12.30")
        .unwrap();
    let PlayScreen::Game(game) = tab.snapshot(Timestamp(60_001)).screen else {
        panic!("game expected");
    };
    assert_eq!(
        game.state,
        GameState::Over(GameResult::BlackWins(WinReason::Timeout))
    );
    tab.apply(&PlayAction::Tick, Timestamp(61_000), "2026.12.30")
        .unwrap();
    tab.close().await;
}

#[test]
fn load_at_fen_opens_the_setup_form_at_that_position() {
    let store = MemoryStore::new();
    let (tab, replaced) = PlayTab::load_at_fen(
        &store,
        engine_choices(),
        "4k3/8/8/8/8/8/8/4KR2 w - - 0 1".into(),
    );
    assert!(replaced.is_empty());
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    assert_eq!(
        view.form.start,
        StartForm::Fen("4k3/8/8/8/8/8/8/4KR2 w - - 0 1".into())
    );
    assert!(view.problems.is_empty());
}

#[tokio::test]
async fn finishing_a_prepared_start_begins_the_clock_when_the_game_is_shown() {
    let mut settings = PlaySettings::default();
    settings.first.clock = ClockSetting::Timed {
        initial_millis: 60_000,
        increment_millis: 0,
    };
    settings.second.clock = settings.first.clock;
    let mut tab = PlayTab::new(settings, Vec::new());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let (game, events) = PlayGame::prepare_with_cancel(start.setup, deps, &start.cancel)
        .await
        .unwrap();
    assert_eq!(game.state(), &GameState::SettingUp);
    let finished = tab.finish_start(
        start.session,
        Ok(StartedGame { game, events }),
        Timestamp(2_500),
    );
    assert!(finished.accepted);
    let PlayScreen::Game(shown) = tab.snapshot(Timestamp(2_500)).screen else {
        panic!("game expected");
    };
    assert_eq!(
        shown.white_clock.as_ref().map(|clock| clock.remaining),
        Some(Millis(60_000))
    );
    let PlayScreen::Game(later) = tab.snapshot(Timestamp(3_500)).screen else {
        panic!("game expected");
    };
    assert_eq!(
        later.white_clock.as_ref().map(|clock| clock.remaining),
        Some(Millis(59_000))
    );
    assert_eq!(tab.orientation(), Orientation::White);
    tab.apply(&PlayAction::Flip, Timestamp(3_500), "2026.12.30")
        .unwrap();
    assert_eq!(tab.orientation(), Orientation::Black);
    tab.close().await;
}

#[tokio::test]
async fn play_tab_analyse_hands_over_finished_game_and_returns_to_setup() {
    let mut tab = PlayTab::new(PlaySettings::default(), Vec::new());
    assert_eq!(tab.orientation(), Orientation::White);
    let expect = tab
        .apply(&PlayAction::Analyse, Timestamp(0), "2026.12.30")
        .unwrap();
    assert!(expect.hand_over.is_none());
    assert!(expect.close_game.is_none());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let (game, events) =
        PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
            .await
            .unwrap();
    tab.finish_start(
        start.session,
        Ok(StartedGame { game, events }),
        Timestamp(0),
    );
    tab.apply(
        &PlayAction::PlayMove(start_move("e2e4")),
        Timestamp(100),
        "2026.12.30",
    )
    .unwrap();
    let running = tab
        .apply(&PlayAction::Analyse, Timestamp(200), "2026.12.30")
        .unwrap();
    assert!(running.hand_over.is_none());
    tab.apply(&PlayAction::Resign, Timestamp(300), "2026.12.30")
        .unwrap();
    let tree = match tab.closing() {
        PlayClosing::HandOver(tree) => *tree,
        other => panic!("expected handover, got {other:?}"),
    };
    let effects = tab
        .apply(&PlayAction::Analyse, Timestamp(400), "2026.12.30")
        .unwrap();
    assert_eq!(effects.hand_over, Some(tree));
    assert!(effects.close_game.is_some());
    assert!(matches!(
        tab.snapshot(Timestamp(400)).screen,
        PlayScreen::Setup(_)
    ));
    assert_eq!(tab.closing(), PlayClosing::Ready);
    assert!(tab.unfinished_game().is_none());
    assert!(tab.is_idle());
    if let Some(old) = effects.close_game {
        old.close().await;
    }
    tab.close().await;
}

#[test]
fn editing_the_setup_clears_a_previous_start_failure() {
    let mut tab = PlayTab::new(PlaySettings::default(), engine_choices());
    tab.apply(
        &PlayAction::EditSetup(SetupEdit::UseEngine {
            side: SideSlot::Second,
            binary: Some(EngineBinary::new("/missing")),
        }),
        Timestamp(0),
        "2026.12.30",
    )
    .unwrap();
    tab.apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    assert!(view.failure.is_some());
    tab.apply(
        &PlayAction::EditSetup(SetupEdit::UseEngine {
            side: SideSlot::Second,
            binary: Some(EngineBinary::new("/opt/stockfish")),
        }),
        Timestamp(0),
        "2026.12.30",
    )
    .unwrap();
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    assert!(view.failure.is_none());
}
