//! Tests for form and snapshots.

use super::*;

#[test]
fn setup_field_names_are_displayed() {
    assert_eq!(SetupField::FirstPlayer.to_string(), "first player");
    assert_eq!(SetupField::SecondPlayer.to_string(), "second player");
    assert_eq!(SetupField::FirstClock.to_string(), "first clock");
    assert_eq!(SetupField::SecondClock.to_string(), "second clock");
    assert_eq!(SetupField::StartPosition.to_string(), "start position");
    assert_eq!(SetupField::OpeningBook.to_string(), "opening book");
    assert_eq!(SetupField::Date.to_string(), "date");
}

#[test]
fn search_tokens_and_random_source_expose_debug_and_values() {
    let token = SearchToken::new(7);
    assert_eq!(token.get(), 7);
    assert_eq!(token.to_string(), "7");
    assert_eq!(format!("{:?}", RandomSource::seeded(1)), "RandomSource");
    assert_eq!(super::super::compute_book_hash::key_at(781), 0);
    assert_eq!(
        super::super::compute_book_hash::key_at(0),
        0x9d39_247e_3377_6d41
    );
}

#[test]
fn setup_form_round_trips_settings_and_applies_every_edit() {
    let settings = PlaySettings {
        colours: ColourChoice::Random,
        first: SideSettings {
            name: "Stockfish".into(),
            player: PlayerSetting::Engine {
                binary: EngineBinary::new("/opt/sf"),
                options: vec![OptionValue::Spin {
                    name: "Threads".into(),
                    value: 2,
                }],
                strength: StrengthSetting::MoveTimeMillis(250),
            },
            clock: ClockSetting::Timed {
                initial_millis: 90_000,
                increment_millis: 1_500,
            },
        },
        second: SideSettings {
            name: "Ada".into(),
            clock: ClockSetting::Unlimited,
            ..SideSettings::default()
        },
        start: StartChoice::Fen("8/8/8/8/8/8/8/K6k w - - 0 1".into()),
        book: BookSettings::Enabled {
            path: PathBuf::from("lines.bin"),
            max_plies: 12,
        },
        turns_board: false,
    };
    let mut form = SetupForm::from_settings(&settings);
    assert_eq!(form.first.name, "Stockfish");
    assert_eq!(form.settings(), Some(settings));
    assert_eq!(
        form.start,
        StartForm::Fen("8/8/8/8/8/8/8/K6k w - - 0 1".into())
    );
    assert_eq!(
        form.book,
        BookForm::Enabled {
            path: "lines.bin".into(),
            max_plies: "12".into()
        }
    );
    let chess960 = PlaySettings {
        start: StartChoice::Chess960(518),
        ..PlaySettings::default()
    };
    let form960 = SetupForm::from_settings(&chess960);
    assert_eq!(
        form960.start,
        StartForm::Fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into())
    );
    assert_eq!(
        SetupForm::default(),
        SetupForm::from_settings(&PlaySettings::default())
    );
    form.apply(SetupEdit::SetColours(ColourChoice::FirstBlack));
    assert_eq!(form.colours, ColourChoice::FirstBlack);
    form.apply(SetupEdit::SetSideName(SideSlot::First, "New".into()));
    assert_eq!(form.first.name, "New");
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "500".into()));
    let PlayerForm::Engine {
        binary,
        options,
        strength,
    } = &form.first.player
    else {
        panic!("engine expected");
    };
    assert_eq!(
        binary.as_ref().map(|item| item.path.as_path()),
        Some(std::path::Path::new("/opt/sf"))
    );
    assert_eq!(options.len(), 1);
    assert_eq!(strength.kind, StrengthKind::Nodes);
    assert_eq!(strength.value, "500");
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/opt/sf")),
    });
    let PlayerForm::Engine { options, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(options.len(), 1);
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/opt/other")),
    });
    let PlayerForm::Engine { options, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert!(options.is_empty());
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, String::new()));
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::MoveTime,
    ));
    let PlayerForm::Engine { strength, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.value, "1");
    form.apply(SetupEdit::UsePerson(SideSlot::First));
    assert_eq!(form.first.player, PlayerForm::Person);
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Depth,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "9".into()));
    assert_eq!(form.first.player, PlayerForm::Person);
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: None,
    });
    let PlayerForm::Engine { strength, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::TimeControl);
    assert!(strength.value.is_empty());
    form.apply(SetupEdit::SetClockMode(SideSlot::First, ClockMode::Timed));
    assert!(matches!(form.first.clock, ClockForm::Timed { .. }));
    form.apply(SetupEdit::SetClockInitial(SideSlot::First, "10".into()));
    form.apply(SetupEdit::SetClockIncrement(SideSlot::First, "3".into()));
    assert_eq!(
        form.first.clock,
        ClockForm::Timed {
            initial_minutes: "10".into(),
            increment_seconds: "3".into()
        }
    );
    form.apply(SetupEdit::SetClockMode(SideSlot::Second, ClockMode::Timed));
    assert_eq!(
        form.second.clock,
        ClockForm::Timed {
            initial_minutes: "3".into(),
            increment_seconds: "2".into()
        }
    );
    form.apply(SetupEdit::SetClockMode(
        SideSlot::Second,
        ClockMode::Unlimited,
    ));
    form.apply(SetupEdit::SetClockInitial(SideSlot::Second, "4".into()));
    form.apply(SetupEdit::SetClockIncrement(SideSlot::Second, "4".into()));
    assert_eq!(form.second.clock, ClockForm::Unlimited);
    form.apply(SetupEdit::SetStartKind(StartKind::Standard));
    form.apply(SetupEdit::SetStartKind(StartKind::Fen));
    assert_eq!(form.start, StartForm::Fen(String::new()));
    form.apply(SetupEdit::SetFen("fen text".into()));
    assert_eq!(form.start, StartForm::Fen("fen text".into()));
    form.apply(SetupEdit::SetStartKind(StartKind::Fen));
    assert_eq!(form.start, StartForm::Fen("fen text".into()));
    form.apply(SetupEdit::SetStartKind(StartKind::Standard));
    assert_eq!(form.start, StartForm::Standard);
    form.apply(SetupEdit::SetFen("ignored".into()));
    assert_eq!(form.start, StartForm::Standard);
    form.apply(SetupEdit::SetStartKind(StartKind::OpeningBook));
    assert_eq!(form.start, StartForm::OpeningBook);
    form.apply(SetupEdit::SetBookEnabled(false));
    assert_eq!(form.book, BookForm::Disabled);
    form.apply(SetupEdit::SetBookPath("ignored".into()));
    assert_eq!(form.book, BookForm::Disabled);
    form.apply(SetupEdit::SetBookEnabled(true));
    assert_eq!(
        form.book,
        BookForm::Enabled {
            path: String::new(),
            max_plies: "40".into()
        }
    );
    form.apply(SetupEdit::SetBookPath("book.bin".into()));
    form.apply(SetupEdit::SetBookMaxPlies("8".into()));
    form.apply(SetupEdit::SetBookEnabled(true));
    assert_eq!(
        form.book,
        BookForm::Enabled {
            path: "book.bin".into(),
            max_plies: "8".into()
        }
    );
    form.apply(SetupEdit::SetBookEnabled(false));
    assert_eq!(form.book, BookForm::Disabled);
    form.apply(SetupEdit::SetBookPath("ignored".into()));
    form.apply(SetupEdit::SetBookMaxPlies("ignored".into()));
    form.apply(SetupEdit::SetStartKind(StartKind::Fen));
    form.apply(SetupEdit::SetBookEnabled(false));
    assert_eq!(form.side(SideSlot::First).name, "New");
}

#[test]
fn setup_form_explains_every_wrong_field_and_blocks_setup() {
    let mut form = SetupForm::default();
    assert!(form.problems().is_empty());
    assert!(form.setup("2026.12.30".into()).is_ok());
    assert!(form.settings().is_some());
    assert!(form.setup(String::new()).is_err());

    form.apply(SetupEdit::SetSideName(SideSlot::First, String::new()));
    assert!(form.problems().is_empty());
    assert!(form.settings().is_some());
    assert!(form.setup("2026.12.30".into()).is_ok());
    form.apply(SetupEdit::SetSideName(SideSlot::First, "A\nB".into()));
    assert_eq!(form.problems()[0].problem, SetupProblem::ControlCharacter);
    form.apply(SetupEdit::SetSideName(SideSlot::First, "Alice".into()));

    form.apply(SetupEdit::SetClockInitial(SideSlot::Second, "x".into()));
    assert_eq!(
        form.problems(),
        vec![
            SetupError::new(SetupField::FirstClock, SetupProblem::NotANumber),
            SetupError::new(SetupField::SecondClock, SetupProblem::NotANumber),
        ]
    );
    form.apply(SetupEdit::SetClockInitial(SideSlot::Second, "0".into()));
    form.apply(SetupEdit::SetClockIncrement(SideSlot::Second, "0".into()));
    assert!(matches!(
        form.problems()[0].problem,
        SetupProblem::InvalidClock(ClockError::InvalidControl)
    ));
    form.apply(SetupEdit::SetClockInitial(SideSlot::Second, "60".into()));
    assert!(form.problems().is_empty());

    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: None,
    });
    assert_eq!(
        form.problems(),
        vec![SetupError::new(
            SetupField::FirstPlayer,
            SetupProblem::EmptyEnginePath
        )]
    );
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/engine")),
    });
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Depth,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "0".into()));
    assert_eq!(form.problems()[0].problem, SetupProblem::ZeroStrength);
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "x".into()));
    assert_eq!(form.problems()[0].problem, SetupProblem::NotANumber);
    form.apply(SetupEdit::SetStrengthValue(
        SideSlot::First,
        "999999999999999999999".into(),
    ));
    assert_eq!(form.problems()[0].problem, SetupProblem::NumberTooLarge);
    form.apply(SetupEdit::SetStrengthValue(
        SideSlot::First,
        "4294967296".into(),
    ));
    assert_eq!(form.problems()[0].problem, SetupProblem::NumberTooLarge);
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::TimeControl,
    ));
    assert!(form.problems().is_empty());
    form.apply(SetupEdit::SetClockMode(
        SideSlot::First,
        ClockMode::Unlimited,
    ));
    let PlayerForm::Engine { strength, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    assert_eq!(strength.value, "1");
    assert!(form.problems().is_empty());
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::TimeControl,
    ));
    assert_eq!(
        form.problems(),
        vec![
            SetupError::new(
                SetupField::FirstClock,
                SetupProblem::ClockRequiredForTimeControl
            ),
            SetupError::new(
                SetupField::SecondClock,
                SetupProblem::ClockRequiredForTimeControl
            ),
        ]
    );
    form.apply(SetupEdit::SetClockMode(SideSlot::First, ClockMode::Timed));
    assert!(form.problems().is_empty());

    form.apply(SetupEdit::SetStartKind(StartKind::Fen));
    form.apply(SetupEdit::SetFen("bad".into()));
    assert_eq!(
        form.problems(),
        vec![SetupError::new(
            SetupField::StartPosition,
            SetupProblem::InvalidFen
        )]
    );
    form.apply(SetupEdit::SetFen("8/8/8/8/8/8/8/K6k w - - 0 1".into()));
    assert!(form.problems().is_empty());

    form.apply(SetupEdit::SetStartKind(StartKind::OpeningBook));
    assert_eq!(
        form.problems(),
        vec![SetupError::new(
            SetupField::OpeningBook,
            SetupProblem::MissingOpeningBook
        )]
    );
    form.apply(SetupEdit::SetBookEnabled(true));
    form.apply(SetupEdit::SetBookPath("book.bin".into()));
    assert_eq!(
        form.problems(),
        vec![SetupError::new(
            SetupField::StartPosition,
            SetupProblem::BookDoesNotDefineStart
        )]
    );
    form.apply(SetupEdit::SetStartKind(StartKind::Standard));
    form.apply(SetupEdit::SetBookPath(String::new()));
    assert_eq!(form.problems()[0].problem, SetupProblem::EmptyBookPath);
    form.apply(SetupEdit::SetBookPath("book.txt".into()));
    assert_eq!(
        form.problems()[0].problem,
        SetupProblem::UnsupportedBookFormat
    );
    form.apply(SetupEdit::SetBookPath("book.pgn".into()));
    assert_eq!(form.problems()[0].problem, SetupProblem::BookIsStartOnly);
    form.apply(SetupEdit::SetBookMaxPlies("x".into()));
    assert_eq!(form.problems()[0].problem, SetupProblem::NotANumber);
    form.apply(SetupEdit::SetBookMaxPlies("0".into()));
    assert_eq!(form.problems()[0].problem, SetupProblem::ZeroMaxPlies);
    form.apply(SetupEdit::SetBookMaxPlies("999999999999999999999".into()));
    assert_eq!(form.problems()[0].problem, SetupProblem::NumberTooLarge);
    form.apply(SetupEdit::SetBookMaxPlies("4294967296".into()));
    assert_eq!(form.problems()[0].problem, SetupProblem::NumberTooLarge);
    form.apply(SetupEdit::SetBookMaxPlies("4".into()));
    form.apply(SetupEdit::SetStartKind(StartKind::OpeningBook));
    assert!(form.problems().is_empty());
    assert!(form.settings().is_some());
    assert!(form.setup("2026.12.30".into()).is_ok());
    let mut multiple = form.clone();
    multiple.apply(SetupEdit::SetStartKind(StartKind::Fen));
    multiple.apply(SetupEdit::SetFen("bad".into()));
    multiple.apply(SetupEdit::SetClockInitial(SideSlot::Second, "x".into()));
    let problems = multiple.problems();
    assert_eq!(problems.len(), 4);
    assert_eq!(problems[0].field, SetupField::FirstClock);
    assert_eq!(problems[1].field, SetupField::SecondClock);
    assert_eq!(problems[2].field, SetupField::StartPosition);
    assert_eq!(problems[3].field, SetupField::OpeningBook);
    assert_eq!(super::super::validate_form::parse_count(" 12 "), Ok(12));
    assert_eq!(
        super::super::validate_form::parse_count(""),
        Err(SetupProblem::NotANumber)
    );
}

#[tokio::test]
async fn snapshot_describes_board_moves_material_and_clocks() {
    let setup = hvh_setup(timed(60_000, 0));
    let mut game = hvh_game(setup, Timestamp(0)).await;
    play(&mut game, "e2e4", Timestamp(1000));
    play(&mut game, "d7d5", Timestamp(2000));
    play(&mut game, "e4d5", Timestamp(3000));
    let snap = game.snapshot(Timestamp(3500), false);
    assert_eq!(snap.state, GameState::WhoseTurn(Color::Black));
    assert_eq!(
        snap.white,
        PlayerSnapshot {
            name: "White".into(),
            engine: false
        }
    );
    assert_eq!(
        snap.black,
        PlayerSnapshot {
            name: "Black".into(),
            engine: false
        }
    );
    assert_eq!(
        snap.moves.as_slice(),
        &[
            MoveSnapshot {
                side: Color::White,
                number: 1,
                san: "e4".into()
            },
            MoveSnapshot {
                side: Color::Black,
                number: 1,
                san: "d5".into()
            },
            MoveSnapshot {
                side: Color::White,
                number: 2,
                san: "exd5".into()
            },
        ]
    );
    assert_eq!(
        snap.last_move,
        Some((shakmaty::Square::E4, shakmaty::Square::D5))
    );
    assert_eq!(
        snap.material,
        kingfisher_domain::count_material::MaterialPoints(1)
    );
    let white = snap.white_clock.clone().unwrap();
    assert_eq!(white.remaining, Millis(58_000));
    assert_eq!(white.text, "00:58.0");
    assert!(!white.low && !white.active);
    let black = snap.black_clock.clone().unwrap();
    assert_eq!(black.remaining, Millis(58_500));
    assert_eq!(black.text, "00:58.5");
    assert!(!black.low && black.active);
    assert_eq!(snap.next_clock_change, Some(Millis(1)));
    assert_eq!(snap.bottom, Color::White);
    assert_eq!(snap.top(), Color::Black);
    assert_eq!(snap.premove, None);
    assert!(!snap.premove_allowed);
    assert!(snap.can_take_back);
    assert_eq!(snap.resign_side, Some(Color::Black));
    let flipped = game.snapshot(Timestamp(3500), true);
    assert_eq!(flipped.bottom, Color::Black);
    assert_eq!(flipped.top(), Color::White);
    game.resign(Color::Black, Timestamp(4000)).unwrap();
    let over = game.snapshot(Timestamp(10_000), false);
    assert_eq!(
        over.state,
        GameState::Over(GameResult::WhiteWins(WinReason::Resignation))
    );
    assert_eq!(over.white_clock.unwrap().remaining, Millis(58_000));
    assert_eq!(over.black_clock.unwrap().remaining, Millis(58_000));
    assert_eq!(over.next_clock_change, None);
    assert!(!over.can_take_back);
    assert_eq!(over.resign_side, None);
    game.close().await;
}

#[tokio::test]
async fn snapshot_marks_low_time_and_freezes_clocks_on_flag_fall() {
    let setup = hvh_setup(timed(3_000, 1_000));
    let mut game = hvh_game(setup, Timestamp(0)).await;
    let before = game.snapshot(Timestamp(0), false);
    let white = before.white_clock.clone().unwrap();
    assert_eq!(white.text, "00:03.0");
    assert!(white.low && white.active);
    assert_eq!(white.remaining, Millis(3_000));
    let black_before = before.black_clock.unwrap();
    assert_eq!(black_before.remaining, Millis(3_000));
    assert!(!black_before.active);
    assert_eq!(before.next_clock_change, Some(Millis(1)));
    game.tick(Timestamp(3_000)).unwrap();
    let after = game.snapshot(Timestamp(5_000), false);
    assert_eq!(
        after.state,
        GameState::Over(GameResult::BlackWins(WinReason::Timeout))
    );
    let white = after.white_clock.unwrap();
    assert_eq!(white.remaining, Millis(0));
    assert_eq!(white.text, "00:00.0");
    assert!(white.low && !white.active);
    assert_eq!(after.black_clock.unwrap().remaining, Millis(3_000));
    assert_eq!(after.next_clock_change, None);
    game.close().await;
}

#[tokio::test]
async fn snapshot_of_person_against_engine_uses_person_bottom_and_premove() {
    let engine = FakeEngine::new();
    let (tx, rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(rx));
    let setup = game_setup(
        engine_side("Stockfish", Strength::Depth(5), timed(60_000, 0)),
        human_side("Alice", timed(60_000, 0)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    let snap = game.snapshot(Timestamp(1500), false);
    assert_eq!(
        snap.state,
        GameState::EngineThinking {
            side: Color::White,
            paused: None
        }
    );
    assert_eq!(
        snap.white,
        PlayerSnapshot {
            name: "Stockfish".into(),
            engine: true
        }
    );
    assert_eq!(
        snap.black,
        PlayerSnapshot {
            name: "Alice".into(),
            engine: false
        }
    );
    assert_eq!(snap.bottom, Color::Black);
    assert!(snap.premove_allowed);
    assert!(!snap.can_offer_draw);
    assert_eq!(snap.resign_side, Some(Color::Black));
    let white = snap.white_clock.unwrap();
    assert_eq!(white.remaining, Millis(58_500));
    assert!(white.active);
    assert_eq!(snap.next_clock_change, Some(Millis(1)));
    game.set_premove(uci("e7e5")).unwrap();
    assert_eq!(
        game.snapshot(Timestamp(1500), false).premove,
        Some(uci("e7e5"))
    );
    drop(tx);
    let reply = game.next_background().await.unwrap();
    game.apply_background(reply, Timestamp(2000)).unwrap();
    let failed = game.snapshot(Timestamp(3000), true);
    assert_eq!(
        failed.state,
        GameState::EngineThinking {
            side: Color::White,
            paused: Some(EngineFailure::Engine(EngineError::Silent))
        }
    );
    assert!(!failed.premove_allowed);
    assert_eq!(failed.bottom, Color::White);
    assert_eq!(failed.next_clock_change, None);
    let white_failed = failed.white_clock.unwrap();
    assert_eq!(white_failed.remaining, Millis(58_000));
    assert!(!white_failed.active);
    game.close().await;
}

#[tokio::test]
async fn snapshot_of_two_engines_is_white_bottom_and_rejects_premoves() {
    let engine = FakeEngine::new();
    let (_tx, rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(rx));
    let setup = game_setup(
        engine_side("Alpha", Strength::Depth(1), timed(60_000, 0)),
        engine_side("Beta", Strength::Depth(1), timed(60_000, 0)),
    );
    let game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    let snap = game.snapshot(Timestamp(500), false);
    assert!(snap.white.engine && snap.black.engine);
    assert_eq!(snap.bottom, Color::White);
    assert!(!snap.premove_allowed);
    assert_eq!(snap.resign_side, Some(Color::White));
    assert!(!snap.can_offer_draw);
    game.close().await;
}

#[tokio::test]
async fn rematch_keeps_settings_and_swaps_random_colours() {
    let first = human_side("First", timed(60_000, 0));
    let second = human_side("Second", timed(30_000, 2_000));
    let mut setup = game_setup(first.clone(), second.clone());
    setup.start = StartChoice::Fen("8/8/8/8/8/8/8/K6k w - - 0 1".into());
    for colours in [ColourChoice::FirstWhite, ColourChoice::FirstBlack] {
        setup.colours = colours;
        let game = hvh_game(setup.clone(), Timestamp(0)).await;
        let rematch = game.rematch_setup("2026.12.31".into());
        assert_eq!(rematch.colours, colours);
        assert_eq!(rematch.start, setup.start);
        assert_eq!(rematch.book, setup.book);
        assert_eq!(rematch.date, "2026.12.31");
        let mut random = RandomSource::seeded(1);
        let before = resolve_setup(setup.clone(), &mut random);
        let mut random = RandomSource::seeded(1);
        let after = resolve_setup(rematch, &mut random);
        assert_eq!(after.white.name, before.white.name);
        assert_eq!(after.black.name, before.black.name);
        assert_eq!(after.white.clock, before.white.clock);
        game.close().await;
    }
    for (word, first_white) in [(0, true), (1, false)] {
        let mut random_setup = setup.clone();
        random_setup.colours = ColourChoice::Random;
        let deps = PlayDeps::new(
            Arc::new(NoopLauncher),
            Arc::new(FakeBooks::default()),
            tokio::runtime::Handle::current(),
            RandomSource::from_rng(FixedRandom::new([word])),
        );
        let game = TestGame::start(random_setup, deps, Timestamp(0))
            .await
            .unwrap();
        let before = game.snapshot(Timestamp(0), false);
        let rematch = game.rematch_setup("2026.12.31".into());
        assert_eq!(
            rematch.colours,
            if first_white {
                ColourChoice::FirstBlack
            } else {
                ColourChoice::FirstWhite
            }
        );
        let mut random = RandomSource::seeded(1);
        let after = resolve_setup(rematch, &mut random);
        assert_eq!(after.white.name, before.black.name);
        assert_eq!(after.black.name, before.white.name);
        let expected = if first_white {
            timed(30_000, 2_000)
        } else {
            timed(60_000, 0)
        };
        assert_eq!(after.white.clock, expected);
        game.close().await;
    }
}

#[test]
fn form_defaults_and_all_remembered_strength_and_clock_kinds_convert() {
    let side = SideForm::default();
    assert!(side.name.is_empty());
    assert_eq!(side.player, PlayerForm::Person);
    assert_eq!(
        side.clock,
        ClockForm::Timed {
            initial_minutes: "3".into(),
            increment_seconds: "2".into()
        }
    );
    let strength = StrengthForm::default();
    assert_eq!(strength.kind, StrengthKind::TimeControl);
    assert!(strength.value.is_empty());
    for (stored, kind, value, unlimited) in [
        (
            StrengthSetting::TimeControl,
            StrengthKind::TimeControl,
            "",
            false,
        ),
        (StrengthSetting::Depth(12), StrengthKind::Depth, "12", true),
        (
            StrengthSetting::Nodes(5000),
            StrengthKind::Nodes,
            "5000",
            true,
        ),
        (
            StrengthSetting::MoveTimeMillis(750),
            StrengthKind::MoveTime,
            "0.75",
            true,
        ),
    ] {
        let clock = if unlimited {
            ClockSetting::Unlimited
        } else {
            ClockSetting::Timed {
                initial_millis: 60_000,
                increment_millis: 0,
            }
        };
        let settings = PlaySettings {
            first: SideSettings {
                name: "Engine".into(),
                player: PlayerSetting::Engine {
                    binary: EngineBinary::new("/engine"),
                    options: Vec::new(),
                    strength: stored,
                },
                clock,
            },
            start: StartChoice::OpeningBook,
            book: BookSettings::Enabled {
                path: PathBuf::from("book.pgn"),
                max_plies: 10,
            },
            ..PlaySettings::default()
        };
        let form = SetupForm::from_settings(&settings);
        assert_eq!(matches!(form.first.clock, ClockForm::Unlimited), unlimited);
        assert_eq!(form.start, StartForm::OpeningBook);
        let PlayerForm::Engine { strength: got, .. } = &form.first.player else {
            panic!("engine expected");
        };
        assert_eq!(got.kind, kind);
        assert_eq!(got.value, value);
        assert_eq!(form.settings(), Some(settings));
    }
    for (kind, expected) in [
        (StrengthKind::Nodes, "1000000"),
        (StrengthKind::MoveTime, "1"),
        (StrengthKind::Depth, "24"),
    ] {
        let mut form = SetupForm::default();
        form.apply(SetupEdit::UseEngine {
            side: SideSlot::First,
            binary: Some(EngineBinary::new("/engine")),
        });
        form.apply(SetupEdit::SetStrengthValue(SideSlot::First, String::new()));
        form.apply(SetupEdit::SetStrengthKind(SideSlot::First, kind));
        let PlayerForm::Engine { strength, .. } = &form.first.player else {
            panic!("engine expected");
        };
        assert_eq!(strength.value, expected);
    }
}

#[test]
fn setup_form_checks_nodes_and_move_time_strength_values() {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/engine")),
    });
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "100".into()));
    assert!(form.problems().is_empty());
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "0".into()));
    assert!(
        form.problems()
            .iter()
            .any(|error| error.field == SetupField::FirstPlayer
                && error.problem == SetupProblem::ZeroStrength)
    );
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::MoveTime,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "250".into()));
    assert!(form.problems().is_empty());
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "x".into()));
    assert!(
        form.problems()
            .iter()
            .any(|error| error.field == SetupField::FirstPlayer
                && error.problem == SetupProblem::NotANumber)
    );
}

#[tokio::test]
async fn snapshot_for_person_white_and_engine_black_uses_white_bottom_and_resign() {
    let engine = FakeEngine::new();
    let setup = game_setup(
        human_side("Alice", timed(60_000, 0)),
        engine_side("Stockfish", Strength::Depth(1), timed(60_000, 0)),
    );
    let game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    let snap = game.snapshot(Timestamp(500), false);
    assert_eq!(snap.state, GameState::WhoseTurn(Color::White));
    assert!(!snap.white.engine && snap.black.engine);
    assert_eq!(snap.bottom, Color::White);
    assert!(!snap.premove_allowed);
    assert_eq!(snap.resign_side, Some(Color::White));
    assert_eq!(game.snapshot(Timestamp(500), true).bottom, Color::Black);
    let id = std::hint::black_box(7_u64);
    assert_eq!(PlaySessionId::new(id).get(), 7);
    game.close().await;
}

#[tokio::test]
async fn snapshot_of_prepared_game_is_still_in_setup() {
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
    let snap = game.snapshot(Timestamp(500), false);
    assert_eq!(snap.state, GameState::SettingUp);
    assert_eq!(snap.next_clock_change, None);
    assert_eq!(snap.resign_side, None);
    assert!(!snap.can_offer_draw);
    assert!(!snap.can_take_back);
    assert!(!snap.white_clock.unwrap().active);
    assert!(snap.moves.is_empty());
    game.begin(Timestamp(100)).unwrap();
    assert_eq!(
        game.snapshot(Timestamp(100), false).state,
        GameState::WhoseTurn(Color::White)
    );
    game.close().await;
}

#[tokio::test]
async fn snapshot_exposes_draw_claims_offers_and_abort_question() {
    let mut game = hvh_game(hvh_setup(timed(600_000, 0)), Timestamp(0)).await;
    let start = game.snapshot(Timestamp(0), false);
    assert_eq!(start.claimable_draw, None);
    assert!(start.can_offer_draw);
    assert!(!start.abort_asks);
    play(&mut game, "e2e4", Timestamp(0));
    assert!(!game.snapshot(Timestamp(0), false).abort_asks);
    play(&mut game, "e7e5", Timestamp(0));
    assert!(game.snapshot(Timestamp(0), false).abort_asks);
    for text in [
        "g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8",
    ] {
        play(&mut game, text, Timestamp(0));
    }
    let claimable = game.snapshot(Timestamp(0), false);
    assert_eq!(
        claimable.claimable_draw,
        Some(DrawReason::ThreefoldRepetition)
    );
    game.close().await;
}

#[test]
fn setup_form_fills_custom_and_stem_engine_names_and_rejects_zero_move_time() {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/opt/engine")),
    });
    form.apply(SetupEdit::SetSideName(SideSlot::First, "Custom".into()));
    let choices = vec![
        EngineChoice {
            name: String::new(),
            binary: EngineBinary::new("/"),
        },
        EngineChoice {
            name: "Named".into(),
            binary: EngineBinary::new("/opt/engine"),
        },
    ];
    let setup = form.setup_for("2026.12.30".into(), &choices).unwrap();
    assert_eq!(setup.first.name, "Custom");
    form.apply(SetupEdit::SetSideName(SideSlot::First, String::new()));
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/")),
    });
    let setup = form.setup_for("2026.12.30".into(), &choices).unwrap();
    assert!(setup.first.name.is_empty());
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::MoveTime,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "0".into()));
    assert_eq!(
        form.problems_with(&choices)[0].problem,
        SetupProblem::ZeroStrength
    );
}

#[test]
fn form_edits_keep_custom_strength_and_clock_choices() {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/engine")),
    });
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Depth,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "12".into()));
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    let PlayerForm::Engine { strength, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::Nodes);
    assert_eq!(strength.value, "12");
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::TimeControl,
    ));
    let PlayerForm::Engine { strength, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::TimeControl);
    assert_eq!(strength.value, "12");

    form.apply(SetupEdit::SetClockPreset {
        side: SideSlot::First,
        preset: Some(ClockPreset::TenFive),
    });
    form.apply(SetupEdit::SetClockMode(SideSlot::First, ClockMode::Timed));
    assert_eq!(
        form.first.clock,
        ClockForm::Timed {
            initial_minutes: "10".into(),
            increment_seconds: "5".into()
        }
    );
    let PlayerForm::Engine { strength, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::TimeControl);
    assert_eq!(strength.value, "12");

    form.apply(SetupEdit::SetClockPreset {
        side: SideSlot::First,
        preset: None,
    });
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::MoveTime,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "5".into()));
    let PlayerForm::Engine { strength, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    assert_eq!(strength.value, "5");
    form.apply(SetupEdit::SetClockMode(
        SideSlot::First,
        ClockMode::Unlimited,
    ));
    let PlayerForm::Engine { strength, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    assert_eq!(strength.value, "5");
}

#[tokio::test]
async fn snapshot_offer_draw_and_resign_follow_the_person_side() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    let start = game.snapshot(Timestamp(0), false);
    assert!(start.white_clock.as_ref().is_some_and(|clock| clock.active));
    assert!(!start.black_clock.as_ref().is_some_and(|clock| clock.active));
    game.offer_draw(Color::White, Timestamp(0)).unwrap();
    assert!(!game.snapshot(Timestamp(0), false).can_offer_draw);
    game.close().await;

    let engine = FakeEngine::new();
    let (_tx, rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(rx));
    let setup = game_setup(
        human_side("Alice", timed(60_000, 0)),
        engine_side("Stockfish", Strength::Depth(5), timed(60_000, 0)),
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
    let snap = game.snapshot(Timestamp(500), false);
    assert!(matches!(
        snap.state,
        GameState::EngineThinking {
            side: Color::Black,
            paused: None
        }
    ));
    assert_eq!(snap.resign_side, Some(Color::White));
    assert!(!snap.can_offer_draw);
    game.close().await;

    let engine = FakeEngine::new();
    let (_tx, rx) = tokio::sync::oneshot::channel();
    engine.push_search(FakeSearch::Wait(rx));
    let setup = game_setup(
        engine_side("Stockfish", Strength::Depth(5), timed(60_000, 0)),
        human_side("Alice", timed(60_000, 0)),
    );
    let game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    engine.wait_searches(1).await;
    let snap = game.snapshot(Timestamp(500), false);
    assert_eq!(snap.resign_side, Some(Color::Black));
    assert!(!snap.can_offer_draw);
    assert_eq!(snap.bottom, Color::Black);
    game.close().await;
}

#[tokio::test]
async fn snapshot_abort_question_needs_two_plies_and_active_state() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    assert!(!game.snapshot(Timestamp(0), false).abort_asks);
    play(&mut game, "e2e4", Timestamp(0));
    assert!(!game.snapshot(Timestamp(0), false).abort_asks);
    play(&mut game, "e7e5", Timestamp(0));
    assert!(game.snapshot(Timestamp(0), false).abort_asks);
    game.resign(Color::White, Timestamp(0)).unwrap();
    assert!(!game.snapshot(Timestamp(0), false).abort_asks);
    game.close().await;
}

#[test]
fn opening_edit_sets_fen_start_and_handles_lossy_setup() {
    let suggestion = kingfisher_domain::name_opening::search_by_name("bongcloud")
        .into_iter()
        .next()
        .expect("opening suggestion");
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseOpening(suggestion));
    let StartForm::Fen(fen) = &form.start else {
        panic!("opening must set a FEN start");
    };
    let parsed: shakmaty::fen::Fen = fen.parse().expect("valid FEN");
    let position = parsed
        .into_position::<Chess>(shakmaty::CastlingMode::Standard)
        .expect("legal position");
    assert_eq!(
        kingfisher_domain::name_opening::find_opening(&position).map(|opening| opening.name),
        Some("Bongcloud Attack")
    );
    assert!(form.problems().is_empty());

    let mut setup = shakmaty::Setup::default();
    setup.castling_rights.add(shakmaty::Square::B1);
    setup.castling_rights.add(shakmaty::Square::C1);
    setup.castling_rights.add(shakmaty::Square::D1);
    let lossy = kingfisher_domain::name_opening::OpeningSuggestion {
        eco: Some("A00"),
        name: "Lossy",
        position: setup,
    };
    form.apply(SetupEdit::UseOpening(lossy));
    assert!(matches!(form.start, StartForm::Fen(_)));
}

#[tokio::test]
async fn the_board_turns_to_the_side_to_move_only_between_two_people() {
    let engine = FakeEngine::new();
    let clock = || timed(60_000, 0);
    let people = (human_side("A", clock()), human_side("B", clock()));
    let robot = engine_side("E", Strength::Depth(5), clock());
    for ((first, second), turns_board, after_one_move) in [
        (people.clone(), true, Color::Black),
        (people.clone(), false, Color::White),
        ((people.0, robot), true, Color::White),
    ] {
        engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
        let setup = GameSetup {
            turns_board,
            ..game_setup(first, second)
        };
        let deps = engine_deps(&engine, Arc::new(FakeBooks::default()), 7);
        let mut game = TestGame::start(setup, deps, Timestamp(0)).await.unwrap();
        assert_eq!(game.snapshot(Timestamp(0), false).bottom, Color::White);
        play(&mut game, "e2e4", Timestamp(100));
        let shown = |flipped| game.snapshot(Timestamp(100), flipped).bottom;
        assert_eq!(shown(false), after_one_move);
        assert_eq!(shown(true), !after_one_move, "turned by hand");
        assert_eq!(game.rematch_setup(String::new()).turns_board, turns_board);
        game.close().await;
    }
}
