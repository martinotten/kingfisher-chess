//! Tests for validate setup.

use super::*;

#[test]
fn invalid_setup_players_and_clocks_name_the_field() {
    let mut setup = hvh_setup(timed(60_000, 0));
    setup.first.name = "  ".into();
    assert!(setup.validate().is_ok());
    setup.first.name = "a".repeat(256);
    assert!(setup.validate().is_ok());
    setup.first.name = "a".repeat(257);
    assert_eq!(
        setup.validate().unwrap_err().problem,
        SetupProblem::NameTooLong
    );
    setup.first.name = "bad\nname".into();
    assert_eq!(
        setup.validate().unwrap_err().problem,
        SetupProblem::ControlCharacter
    );
    setup.first.name = "Okay".into();
    setup.second.clock = TimeControl::Timed(Vec::new());
    assert!(matches!(
        setup.validate().unwrap_err(),
        SetupError {
            field: SetupField::SecondClock,
            problem: SetupProblem::InvalidClock(_)
        }
    ));
}

#[test]
fn invalid_engine_path_and_options_are_named() {
    let mut setup = engine_setup_mut();
    engine_part(&mut setup).binary.path = PathBuf::new();
    assert_setup_error(
        &setup,
        SetupField::FirstPlayer,
        SetupProblem::EmptyEnginePath,
    );
    engine_part(&mut setup).binary.path = PathBuf::from("/fake");
    engine_part(&mut setup).options.push(OptionValue::String {
        name: "Hash".into(),
        value: "a\nb".into(),
    });
    assert_setup_error(&setup, SetupField::FirstPlayer, SetupProblem::InvalidOption);
}

#[test]
fn zero_engine_strengths_are_named() {
    let mut setup = engine_setup_mut();
    for strength in [
        Strength::Depth(0),
        Strength::Nodes(0),
        Strength::MoveTime(Millis(0)),
    ] {
        engine_part(&mut setup).strength = strength;
        assert_setup_error(&setup, SetupField::FirstPlayer, SetupProblem::ZeroStrength);
    }
}

#[test]
fn time_control_strength_requires_clocks_on_both_sides() {
    let mut setup = game_setup(
        engine_side("Engine", Strength::TimeControl, TimeControl::Unlimited),
        human_side("Human", timed(60_000, 0)),
    );
    assert_setup_error(
        &setup,
        SetupField::FirstClock,
        SetupProblem::ClockRequiredForTimeControl,
    );
    setup.first.clock = timed(60_000, 0);
    setup.second.clock = TimeControl::Unlimited;
    assert_setup_error(
        &setup,
        SetupField::SecondClock,
        SetupProblem::ClockRequiredForTimeControl,
    );
    setup.second.clock = timed(30_000, 0);
    assert!(setup.validate().is_ok());
}

#[test]
fn invalid_start_choices_name_the_start_field() {
    let mut setup = hvh_setup(timed(60_000, 0));
    setup.start = StartChoice::Fen("garbage".into());
    assert_setup_error(&setup, SetupField::StartPosition, SetupProblem::InvalidFen);
    setup.start = StartChoice::Chess960(960);
    assert_setup_error(
        &setup,
        SetupField::StartPosition,
        SetupProblem::Chess960OutOfRange,
    );
    setup.start = StartChoice::OpeningBook;
    assert_setup_error(
        &setup,
        SetupField::OpeningBook,
        SetupProblem::MissingOpeningBook,
    );
    setup.book = Some(BookSetup {
        path: PathBuf::from("book.bin"),
        max_plies: 40,
    });
    assert_setup_error(
        &setup,
        SetupField::StartPosition,
        SetupProblem::BookDoesNotDefineStart,
    );
    setup.book = Some(BookSetup {
        path: PathBuf::from("book.pgn"),
        max_plies: 40,
    });
    assert!(setup.validate().is_ok());
}

#[test]
fn invalid_book_fields_are_named() {
    let mut setup = hvh_setup(timed(60_000, 0));
    setup.book = Some(BookSetup {
        path: PathBuf::from("book.pgn"),
        max_plies: 40,
    });
    assert_setup_error(
        &setup,
        SetupField::OpeningBook,
        SetupProblem::BookIsStartOnly,
    );
    setup.book = Some(BookSetup {
        path: PathBuf::new(),
        max_plies: 40,
    });
    assert_setup_error(&setup, SetupField::OpeningBook, SetupProblem::EmptyBookPath);
    setup.book = Some(BookSetup {
        path: PathBuf::from("book.txt"),
        max_plies: 40,
    });
    assert_setup_error(
        &setup,
        SetupField::OpeningBook,
        SetupProblem::UnsupportedBookFormat,
    );
    setup.book = Some(BookSetup {
        path: PathBuf::from("book.bin"),
        max_plies: 0,
    });
    assert_setup_error(&setup, SetupField::OpeningBook, SetupProblem::ZeroMaxPlies);
}

#[test]
fn invalid_dates_name_the_date_field() {
    let mut setup = hvh_setup(timed(60_000, 0));
    setup.date = " ".into();
    assert_setup_error(&setup, SetupField::Date, SetupProblem::EmptyDate);
    setup.date = "2026\n30".into();
    assert_setup_error(&setup, SetupField::Date, SetupProblem::ControlCharacter);
    setup.date = "2026.12.30".into();
    assert!(setup.validate().is_ok());
}

#[test]
fn chess960_numbers_build_known_back_ranks() {
    assert_eq!(
        create_start::chess960_fen(518).unwrap(),
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
    );
    assert_eq!(
        create_start::chess960_fen(0).unwrap(),
        "bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w KQkq - 0 1"
    );
    assert_eq!(
        create_start::chess960_fen(959).unwrap(),
        "rkrnnqbb/pppppppp/8/8/8/8/PPPPPPPP/RKRNNQBB w KQkq - 0 1"
    );
    let error = create_start::chess960_fen(960).unwrap_err();
    assert_eq!(error.problem, SetupProblem::Chess960OutOfRange);
    let content = create_start::build_start(&StartChoice::Chess960(518)).unwrap();
    assert_eq!(
        content.start.castling_mode(),
        shakmaty::CastlingMode::Chess960
    );
    let error = create_start::build_start(&StartChoice::OpeningBook).unwrap_err();
    assert_eq!(error.problem, SetupProblem::BookDoesNotDefineStart);
}

#[test]
fn colours_are_fixed_or_chosen_by_the_passed_randomness() {
    let mut setup = game_setup(
        human_side("First", timed(60_000, 0)),
        human_side("Second", timed(60_000, 0)),
    );
    let mut random = RandomSource::from_rng(FixedRandom::new([0]));
    setup.colours = ColourChoice::Random;
    let resolved = resolve_setup(setup.clone(), &mut random);
    assert_eq!(resolved.white.name, "First");
    assert_eq!(resolved.black.name, "Second");
    let mut random = RandomSource::from_rng(FixedRandom::new([1]));
    let resolved = resolve_setup(setup.clone(), &mut random);
    assert_eq!(resolved.white.name, "Second");
    assert_eq!(resolved.black.name, "First");
    setup.colours = ColourChoice::FirstBlack;
    let resolved = resolve_setup(setup, &mut random);
    assert_eq!(resolved.white.name, "Second");
}

#[test]
fn setup_validate_method_reports_valid_and_invalid_setups() {
    let setup = hvh_setup(timed(60_000, 0));
    assert!(setup.validate().is_ok());
    let mut bad = setup;
    bad.date.clear();
    assert_eq!(bad.validate().unwrap_err().field, SetupField::Date);
}

#[test]
fn build_start_reports_invalid_fen_and_book_choices() {
    assert_eq!(
        create_start::build_start(&StartChoice::Fen("bad".into()))
            .unwrap_err()
            .problem,
        SetupProblem::InvalidFen
    );
    assert_eq!(
        create_start::build_start(&StartChoice::OpeningBook)
            .unwrap_err()
            .problem,
        SetupProblem::BookDoesNotDefineStart
    );
}

#[test]
fn setup_field_validation_checks_each_field_on_its_own() {
    let mut setup = hvh_setup(timed(60_000, 0));
    assert!(setup.validate_field(SetupField::FirstClock).is_ok());
    setup.first.name.clear();
    assert!(setup.validate_field(SetupField::FirstPlayer).is_ok());
    assert!(setup.validate_field(SetupField::SecondPlayer).is_ok());
    setup.first.name = "First".into();
    setup.second.name.clear();
    assert!(setup.validate_field(SetupField::SecondPlayer).is_ok());
    setup.second.name = "Second".into();
    setup.first.clock = TimeControl::Timed(Vec::new());
    assert!(matches!(
        setup
            .validate_field(SetupField::FirstClock)
            .unwrap_err()
            .problem,
        SetupProblem::InvalidClock(ClockError::InvalidControl)
    ));
    assert!(setup.validate_field(SetupField::SecondClock).is_ok());
    setup.first.clock = timed(60_000, 0);
    setup.second.clock = TimeControl::Timed(Vec::new());
    assert!(matches!(
        setup
            .validate_field(SetupField::SecondClock)
            .unwrap_err()
            .problem,
        SetupProblem::InvalidClock(ClockError::InvalidControl)
    ));
    setup.second.clock = timed(60_000, 0);
    setup.start = StartChoice::Fen("bad".into());
    assert_eq!(
        setup
            .validate_field(SetupField::StartPosition)
            .unwrap_err()
            .problem,
        SetupProblem::InvalidFen
    );
    setup.start = StartChoice::Standard;
    setup.book = Some(book_setup("book.bin", 0));
    assert_eq!(
        setup
            .validate_field(SetupField::OpeningBook)
            .unwrap_err()
            .problem,
        SetupProblem::ZeroMaxPlies
    );
    setup.book = None;
    setup.date.clear();
    assert_eq!(
        setup.validate_field(SetupField::Date).unwrap_err().problem,
        SetupProblem::EmptyDate
    );
    setup.date = "2026.12.30".into();
    let engine = || {
        game_setup(
            engine_side("Engine", Strength::TimeControl, TimeControl::Unlimited),
            human_side("Human", timed(60_000, 0)),
        )
    };
    let mut clocks = engine();
    assert_eq!(
        clocks
            .validate_field(SetupField::FirstClock)
            .unwrap_err()
            .problem,
        SetupProblem::ClockRequiredForTimeControl
    );
    assert!(clocks.validate_field(SetupField::SecondClock).is_ok());
    clocks.first.clock = timed(60_000, 0);
    clocks.second.clock = TimeControl::Unlimited;
    assert!(clocks.validate_field(SetupField::FirstClock).is_ok());
    assert_eq!(
        clocks
            .validate_field(SetupField::SecondClock)
            .unwrap_err()
            .problem,
        SetupProblem::ClockRequiredForTimeControl
    );
    let mut bad = hvh_setup(timed(60_000, 0));
    bad.first.name = "bad\nname".into();
    bad.second.name.clear();
    assert_eq!(bad.validate().unwrap_err().field, SetupField::FirstPlayer);
}
