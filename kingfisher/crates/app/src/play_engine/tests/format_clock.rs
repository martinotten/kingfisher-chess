//! Tests for clock and format.

use super::*;

#[test]
fn multi_period_time_control_tag_includes_moves() {
    let period = Period {
        moves: Some(40),
        time: Millis(60_000),
        increment: Millis(1_000),
    };
    let finish = Period {
        moves: None,
        time: Millis(30_000),
        increment: Millis(500),
    };
    let tag = super::super::edit_move_tree::format_time_control_tag(
        &TimeControl::Timed(vec![period, finish]),
        &TimeControl::Unlimited,
    );
    assert_eq!(tag, "40/60+1:30+0.500/-");
}

#[tokio::test]
async fn black_engine_clock_request_uses_periods_and_move_counts() {
    let engine = FakeEngine::new();
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    engine.push_search(FakeSearch::Immediate(Ok(search_end(Some(move_at(
        after_e4, "e7e5",
    ))))));
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
    let black_clock = TimeControl::Timed(vec![
        Period {
            moves: Some(2),
            time: Millis(1_000),
            increment: Millis(100),
        },
        Period {
            moves: None,
            time: Millis(500),
            increment: Millis(50),
        },
    ]);
    let setup = game_setup(
        human_side("White", timed(30_000, 0)),
        engine_side("Engine", Strength::TimeControl, black_clock),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    play(&mut game, "e2e4", Timestamp(0));
    engine.wait_searches(1).await;
    {
        let requests = engine.requests();
        let SearchLimit::Clock(first) = &requests[0].limit else {
            panic!("clock limit expected");
        };
        assert_eq!(first.moves_to_go, Some(2));
    }
    let event = game.next_background().await.unwrap();
    game.apply_background(event, Timestamp(0)).unwrap();
    play(&mut game, "g1f3", Timestamp(0));
    engine.wait_searches(2).await;
    let requests = engine.requests();
    let SearchLimit::Clock(clock) = requests[1].limit else {
        panic!("clock limit expected");
    };
    assert_eq!(clock.black_increment, std::time::Duration::from_millis(100));
    assert_eq!(clock.white_increment, std::time::Duration::from_millis(0));
    assert_eq!(clock.moves_to_go, Some(1));
    game.close().await;
}

#[test]
fn active_period_handles_limits_open_ended_and_exhausted_controls() {
    use super::super::build_search::active_period;
    assert_eq!(active_period(&TimeControl::Unlimited, 0), (Millis(0), None));
    let control = TimeControl::Timed(vec![
        Period {
            moves: Some(2),
            time: Millis(1_000),
            increment: Millis(10),
        },
        Period {
            moves: Some(2),
            time: Millis(1_000),
            increment: Millis(20),
        },
        Period {
            moves: None,
            time: Millis(500),
            increment: Millis(30),
        },
    ]);
    assert_eq!(active_period(&control, 0), (Millis(10), Some(2)));
    assert_eq!(active_period(&control, 1), (Millis(10), Some(1)));
    assert_eq!(active_period(&control, 2), (Millis(20), Some(2)));
    assert_eq!(active_period(&control, 4), (Millis(30), None));
    let finite = TimeControl::Timed(vec![Period {
        moves: Some(2),
        time: Millis(1_000),
        increment: Millis(40),
    }]);
    assert_eq!(active_period(&finite, 5), (Millis(40), None));
}

#[tokio::test]
async fn black_clock_request_does_not_borrow_white_moves_to_go() {
    let engine = FakeEngine::new();
    let after_e4 = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
    engine.push_search(FakeSearch::WaitCancel(Ok(search_end(None))));
    let white_clock = TimeControl::Timed(vec![
        Period {
            moves: Some(5),
            time: Millis(30_000),
            increment: Millis(0),
        },
        Period {
            moves: None,
            time: Millis(30_000),
            increment: Millis(0),
        },
    ]);
    let setup = game_setup(
        human_side("White", white_clock),
        engine_side("Engine", Strength::TimeControl, timed(10_000, 0)),
    );
    let mut game = TestGame::start(
        setup,
        engine_deps(&engine, Arc::new(FakeBooks::default()), 7),
        Timestamp(0),
    )
    .await
    .unwrap();
    play(&mut game, "e2e4", Timestamp(0));
    engine.wait_searches(1).await;
    let SearchLimit::Clock(clock) = engine.requests().pop().unwrap().limit else {
        panic!("clock limit expected");
    };
    assert_eq!(clock.moves_to_go, None);
    let _ = after_e4;
    game.close().await;
}

#[test]
fn clock_text_formats_units_low_time_and_next_visible_change() {
    use super::super::describe_clock::{clock_face, format_clock, next_clock_change};
    assert_eq!(format_clock(Millis(0)), "00:00.0");
    assert_eq!(format_clock(Millis(999)), "00:00.9");
    assert_eq!(format_clock(Millis(59_999)), "00:59.9");
    assert_eq!(format_clock(Millis(60_000)), "01:00");
    assert_eq!(format_clock(Millis(3_599_000)), "59:59");
    assert_eq!(format_clock(Millis(3_600_000)), "1:00:00");
    assert_eq!(format_clock(Millis(3_661_000)), "1:01:01");
    let low = clock_face(Millis(19_999), true);
    assert!(low.low && low.active);
    assert_eq!(low.text, "00:19.9");
    let normal = clock_face(Millis(20_000), false);
    assert!(!normal.low && !normal.active);
    assert_eq!(next_clock_change(Millis(0)), Millis(0));
    assert_eq!(next_clock_change(Millis(50)), Millis(50));
    assert_eq!(next_clock_change(Millis(59_950)), Millis(51));
    assert_eq!(next_clock_change(Millis(59_999)), Millis(100));
    assert_eq!(next_clock_change(Millis(60_000)), Millis(1));
    assert_eq!(next_clock_change(Millis(60_500)), Millis(501));
    assert_eq!(next_clock_change(Millis(61_000)), Millis(1));
}

#[test]
fn seconds_text_parses_exactly_and_formats_without_trailing_zeros() {
    use super::super::describe_clock::{format_seconds, parse_seconds};
    for (text, millis) in [
        ("3", 3_000),
        ("180", 180_000),
        ("1.5", 1_500),
        ("0.05", 50),
        ("60.001", 60_001),
        (" 2 ", 2_000),
    ] {
        assert_eq!(parse_seconds(text), Ok(Millis(millis)));
    }
    for bad in [
        "", " ", "abc", "1.", ".5", "1.2345", "1,5", "-1", "1.2.3", "1 2", "é", "1.é",
    ] {
        assert_eq!(parse_seconds(bad), Err(SetupProblem::NotANumber), "{bad}");
    }
    assert_eq!(
        parse_seconds("999999999999999999999"),
        Err(SetupProblem::NumberTooLarge)
    );
    assert_eq!(
        parse_seconds("18446744073709551615"),
        Err(SetupProblem::NumberTooLarge)
    );
    assert_eq!(format_seconds(Millis(180_000)), "180");
    assert_eq!(format_seconds(Millis(1_500)), "1.5");
    assert_eq!(format_seconds(Millis(50)), "0.05");
    assert_eq!(format_seconds(Millis(60_001)), "60.001");
    assert_eq!(format_seconds(Millis(0)), "0");
}

#[test]
fn minute_clock_parsing_formatting_presets_and_swaps_cover_units() {
    use super::super::describe_clock::{format_minutes, parse_minutes};
    assert_eq!(parse_minutes(" 1.5 "), Ok(Millis(90_000)));
    assert_eq!(parse_minutes("0.00001"), Ok(Millis(1)));
    assert_eq!(parse_minutes("2"), Ok(Millis(120_000)));
    assert_eq!(parse_minutes(""), Err(SetupProblem::NotANumber));
    assert_eq!(parse_minutes("é"), Err(SetupProblem::NotANumber));
    assert_eq!(parse_minutes("1."), Err(SetupProblem::NotANumber));
    assert_eq!(parse_minutes("1.123456"), Err(SetupProblem::NotANumber));
    assert_eq!(parse_minutes("1.x"), Err(SetupProblem::NotANumber));
    assert_eq!(parse_minutes("x"), Err(SetupProblem::NotANumber));
    assert_eq!(
        parse_minutes("99999999999999999999999999999999999999999999"),
        Err(SetupProblem::NumberTooLarge)
    );
    assert_eq!(
        parse_minutes("999999999999999999999999999999"),
        Err(SetupProblem::NumberTooLarge)
    );
    assert_eq!(format_minutes(Millis(60_000)), "1");
    assert_eq!(format_minutes(Millis(90_000)), "1.5");
    assert_eq!(format_minutes(Millis(60_001)), "1.00002");

    let mut form = SetupForm::default();
    form.apply(SetupEdit::SetColours(ColourChoice::FirstBlack));
    form.apply(SetupEdit::SwapSides);
    assert_eq!(form.colours, ColourChoice::FirstWhite);
    form.apply(SetupEdit::SwapSides);
    assert_eq!(form.colours, ColourChoice::FirstBlack);
    form.apply(SetupEdit::SetColours(ColourChoice::Random));
    form.apply(SetupEdit::SetSideName(SideSlot::First, "A".into()));
    form.apply(SetupEdit::SetSideName(SideSlot::Second, "B".into()));
    form.apply(SetupEdit::SwapSides);
    assert_eq!(form.first.name, "B");
    assert_eq!(form.second.name, "A");
    form.apply(SetupEdit::SetColours(ColourChoice::FirstWhite));
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::Second,
        binary: Some(EngineBinary::new("/engine")),
    });
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::Second,
        StrengthKind::TimeControl,
    ));
    form.apply(SetupEdit::SetClockPreset {
        side: SideSlot::First,
        preset: None,
    });
    assert_eq!(form.first.clock, ClockForm::Unlimited);
    assert_eq!(form.second.clock, ClockForm::Unlimited);
    let PlayerForm::Engine { strength, .. } = &form.second.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    assert_eq!(strength.value, "1");
    form.apply(SetupEdit::SetDifferentClocks(true));
    for (preset, minutes, increment) in [
        (ClockPreset::OneZero, "1", "0"),
        (ClockPreset::ThreeTwo, "3", "2"),
        (ClockPreset::FiveZero, "5", "0"),
        (ClockPreset::TenFive, "10", "5"),
        (ClockPreset::FifteenTen, "15", "10"),
    ] {
        form.apply(SetupEdit::SetClockPreset {
            side: SideSlot::Second,
            preset: Some(preset),
        });
        assert_eq!(
            form.second.clock,
            ClockForm::Timed {
                initial_minutes: minutes.into(),
                increment_seconds: increment.into()
            }
        );
    }
    assert_eq!(form.first.clock, ClockForm::Unlimited);
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::Second,
        StrengthKind::TimeControl,
    ));
    form.apply(SetupEdit::SetClockPreset {
        side: SideSlot::Second,
        preset: None,
    });
    let PlayerForm::Engine { strength, .. } = &form.second.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    form.apply(SetupEdit::SetClockPreset {
        side: SideSlot::First,
        preset: Some(ClockPreset::ThreeTwo),
    });
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::Second,
        StrengthKind::TimeControl,
    ));
    form.apply(SetupEdit::SetClockPreset {
        side: SideSlot::Second,
        preset: None,
    });
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::Second,
        StrengthKind::TimeControl,
    ));
    form.apply(SetupEdit::SetDifferentClocks(false));
    assert_eq!(form.second.clock, form.first.clock);
    let PlayerForm::Engine { strength, .. } = &form.second.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::TimeControl);
    assert_eq!(form.side(SideSlot::First).name, "B");
    assert_eq!(form.side(SideSlot::Second).name, "A");
    assert_eq!(ClockPreset::OneZero.minutes(), 1);
    assert_eq!(ClockPreset::OneZero.increment_seconds(), 0);
    assert_eq!(ClockPreset::ThreeTwo.minutes(), 3);
    assert_eq!(ClockPreset::ThreeTwo.increment_seconds(), 2);
    assert_eq!(ClockPreset::FiveZero.minutes(), 5);
    assert_eq!(ClockPreset::TenFive.minutes(), 10);
    assert_eq!(ClockPreset::TenFive.increment_seconds(), 5);
    assert_eq!(ClockPreset::FifteenTen.minutes(), 15);
    assert_eq!(ClockPreset::FifteenTen.increment_seconds(), 10);
}

#[test]
fn clock_next_change_keeps_the_minute_boundary_and_rejects_other_scripts() {
    use super::super::describe_clock::next_clock_change;
    assert_eq!(next_clock_change(Millis(0)), Millis(0));
    assert_eq!(next_clock_change(Millis(59_999)), Millis(100));
    assert_eq!(next_clock_change(Millis(60_000)), Millis(1));
    assert_eq!(next_clock_change(Millis(60_999)), Millis(1_000));
    assert_eq!(
        super::super::describe_clock::parse_seconds("٢"),
        Err(SetupProblem::NotANumber)
    );
    assert_eq!(
        super::super::describe_clock::parse_seconds("1.٢"),
        Err(SetupProblem::NotANumber)
    );
    assert_eq!(
        super::super::describe_clock::parse_minutes("٢"),
        Err(SetupProblem::NotANumber)
    );
    assert_eq!(
        super::super::describe_clock::parse_minutes("1.٢"),
        Err(SetupProblem::NotANumber)
    );
}

#[test]
fn next_clock_change_is_exact_around_one_minute() {
    use super::super::describe_clock::next_clock_change;
    assert_eq!(next_clock_change(Millis(59_998)), Millis(99));
    assert_eq!(next_clock_change(Millis(59_999)), Millis(100));
    assert_eq!(next_clock_change(Millis(60_000)), Millis(1));
    assert_eq!(next_clock_change(Millis(60_001)), Millis(2));
}
