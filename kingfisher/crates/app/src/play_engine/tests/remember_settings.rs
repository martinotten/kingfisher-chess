//! Tests for remembered settings.

use super::*;

#[test]
fn default_settings_convert_to_a_valid_3_plus_2_setup() {
    let settings = PlaySettings::default();
    assert_eq!(settings.colours, ColourChoice::FirstWhite);
    assert_eq!(settings.start, StartChoice::Standard);
    assert_eq!(settings.book, BookSettings::Disabled);
    let setup = SetupForm::from_settings(&settings)
        .setup("2026.12.30".into())
        .expect("a complete form");
    assert!(setup.validate().is_ok());
    assert!(setup.first.name.is_empty());
    assert_eq!(setup.first.clock, timed(180_000, 2_000));
    assert_eq!(setup.date, "2026.12.30");
}

#[test]
fn settings_round_trip_uses_one_key_per_meaning() {
    let settings = PlaySettings {
        colours: ColourChoice::Random,
        first: SideSettings {
            name: "Stockfish".into(),
            player: PlayerSetting::Engine {
                binary: EngineBinary::new("/opt/stockfish"),
                options: vec![OptionValue::Spin {
                    name: "Threads".into(),
                    value: 2,
                }],
                strength: StrengthSetting::TimeControl,
            },
            clock: ClockSetting::Timed {
                initial_millis: 300_000,
                increment_millis: 3_000,
            },
        },
        second: SideSettings {
            clock: ClockSetting::Timed {
                initial_millis: 60_000,
                increment_millis: 0,
            },
            ..SideSettings::default()
        },
        start: StartChoice::Fen(
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1".into(),
        ),
        book: BookSettings::Enabled {
            path: PathBuf::from("book.bin"),
            max_plies: 12,
        },
        turns_board: true,
    };
    let store = MemoryStore::new();
    settings.save(&store).unwrap();
    for key in [
        COLOURS_KEY,
        FIRST_PLAYER_KEY,
        SECOND_PLAYER_KEY,
        START_KEY,
        BOOK_KEY,
        TURNS_BOARD_KEY,
    ] {
        assert!(store.read(key).is_some(), "{key}");
    }
    let loaded = PlaySettings::load(&store);
    assert_eq!(loaded.settings, settings);
    assert!(loaded.replaced.is_empty());
    let setup = SetupForm::from_settings(&settings)
        .setup("2026.12.30".into())
        .expect("a complete form");
    assert!(setup.validate().is_ok());
    assert_eq!(setup.first.clock, timed(300_000, 3_000));
}

#[test]
fn invalid_stored_setting_is_reported_and_other_keys_survive() {
    let settings = PlaySettings {
        colours: ColourChoice::FirstBlack,
        second: SideSettings {
            name: "Alice".into(),
            ..SideSettings::default()
        },
        ..PlaySettings::default()
    };
    let store = MemoryStore::new();
    settings.save(&store).unwrap();
    store.write(COLOURS_KEY, "{\"bogus\":true}").unwrap();
    store.write(START_KEY, "\"Fen\"").unwrap();
    let loaded = PlaySettings::load(&store);
    assert_eq!(
        loaded.replaced,
        vec![SettingName::Colours, SettingName::StartPosition]
    );
    assert_eq!(loaded.settings.colours, ColourChoice::default());
    assert_eq!(loaded.settings.start, StartChoice::Standard);
    assert_eq!(loaded.settings.second.name, "Alice");
}

#[test]
fn setting_validators_reject_broken_values() {
    let mut settings = PlaySettings::default();
    settings.first.clock = ClockSetting::Timed {
        initial_millis: 0,
        increment_millis: 0,
    };
    let store = MemoryStore::new();
    assert!(settings.save(&store).is_err());
    let mut settings = PlaySettings::default();
    settings.first.player = PlayerSetting::Engine {
        binary: EngineBinary::new(""),
        options: Vec::new(),
        strength: StrengthSetting::Depth(20),
    };
    assert!(matches!(
        PlaySettings::load(&stored_with(FIRST_PLAYER_KEY, &settings.first))
            .replaced
            .as_slice(),
        [SettingName::FirstPlayer]
    ));
    settings.first.player = PlayerSetting::Engine {
        binary: EngineBinary::new("/engine"),
        options: vec![OptionValue::Combo {
            name: "Style".into(),
            value: "bad\n".into(),
        }],
        strength: StrengthSetting::TimeControl,
    };
    assert_eq!(
        PlaySettings::load(&stored_with(FIRST_PLAYER_KEY, &settings.first)).replaced,
        vec![SettingName::FirstPlayer]
    );
    settings.first.player = PlayerSetting::Engine {
        binary: EngineBinary::new("/engine"),
        options: Vec::new(),
        strength: StrengthSetting::MoveTimeMillis(0),
    };
    assert_eq!(
        PlaySettings::load(&stored_with(FIRST_PLAYER_KEY, &settings.first)).replaced,
        vec![SettingName::FirstPlayer]
    );
    settings.first.player = PlayerSetting::Human;
    settings.first.name.clear();
    assert!(
        PlaySettings::load(&stored_with(FIRST_PLAYER_KEY, &settings.first))
            .replaced
            .is_empty()
    );
}

#[test]
fn settings_names_may_be_empty_but_short_and_printable() {
    assert!(
        PlaySettings::load(&stored_with(
            FIRST_PLAYER_KEY,
            &SideSettings {
                name: "  ".into(),
                ..SideSettings::default()
            }
        ))
        .replaced
        .is_empty()
    );
    for bad in ["a".repeat(257), "bad\nname".to_string()] {
        let side = SideSettings {
            name: bad,
            ..SideSettings::default()
        };
        let loaded = PlaySettings::load(&stored_with(FIRST_PLAYER_KEY, &side));
        assert_eq!(loaded.replaced, vec![SettingName::FirstPlayer]);
        assert!(loaded.settings.first.name.is_empty());
    }
    let side = SideSettings {
        name: "a".repeat(256),
        ..SideSettings::default()
    };
    assert!(
        PlaySettings::load(&stored_with(FIRST_PLAYER_KEY, &side))
            .replaced
            .is_empty()
    );
}

#[test]
fn settings_accept_positive_engine_strengths_and_reject_zero() {
    for strength in [
        StrengthSetting::Depth(5),
        StrengthSetting::Nodes(1_000),
        StrengthSetting::MoveTimeMillis(1),
    ] {
        let side = engine_side_with(strength);
        assert!(
            PlaySettings::load(&stored_with(FIRST_PLAYER_KEY, &side))
                .replaced
                .is_empty()
        );
    }
    for strength in [
        StrengthSetting::Depth(0),
        StrengthSetting::Nodes(0),
        StrengthSetting::MoveTimeMillis(0),
    ] {
        let side = engine_side_with(strength);
        assert_eq!(
            PlaySettings::load(&stored_with(FIRST_PLAYER_KEY, &side)).replaced,
            vec![SettingName::FirstPlayer]
        );
    }
}

#[test]
fn start_and_book_choice_validators_reject_broken_values() {
    let bad_fen = stored_with(START_KEY, &StartChoice::Fen("bad".into()));
    assert_eq!(
        PlaySettings::load(&bad_fen).replaced,
        vec![SettingName::StartPosition]
    );
    let bad_960 = stored_with(START_KEY, &StartChoice::Chess960(960));
    assert_eq!(
        PlaySettings::load(&bad_960).replaced,
        vec![SettingName::StartPosition]
    );
    let bad_book = stored_with(
        BOOK_KEY,
        &BookSettings::Enabled {
            path: PathBuf::from("book.txt"),
            max_plies: 40,
        },
    );
    assert_eq!(
        PlaySettings::load(&bad_book).replaced,
        vec![SettingName::OpeningBook]
    );
    let zero_book = stored_with(
        BOOK_KEY,
        &BookSettings::Enabled {
            path: PathBuf::from("book.bin"),
            max_plies: 0,
        },
    );
    assert_eq!(
        PlaySettings::load(&zero_book).replaced,
        vec![SettingName::OpeningBook]
    );
}

#[test]
fn stored_engine_strengths_and_unlimited_clocks_convert() {
    assert_eq!(StrengthSetting::default(), StrengthSetting::Depth(24));
    let strengths = [
        (StrengthSetting::Depth(4), Strength::Depth(4)),
        (StrengthSetting::Nodes(100), Strength::Nodes(100)),
        (
            StrengthSetting::MoveTimeMillis(250),
            Strength::MoveTime(Millis(250)),
        ),
    ];
    for (stored, expected) in strengths {
        let settings = PlaySettings {
            first: SideSettings {
                clock: ClockSetting::Unlimited,
                player: PlayerSetting::Engine {
                    binary: EngineBinary::new("/engine"),
                    options: Vec::new(),
                    strength: stored,
                },
                ..SideSettings::default()
            },
            ..PlaySettings::default()
        };
        let setup = SetupForm::from_settings(&settings)
            .setup("2026.12.30".into())
            .expect("a complete form");
        assert_eq!(setup.first.clock, TimeControl::Unlimited);
        let SidePlayer::Engine(engine) = setup.first.player else {
            panic!("engine expected");
        };
        assert_eq!(engine.strength, expected);
    }
}

#[test]
fn stored_zero_depth_and_nodes_are_invalid() {
    for strength in [StrengthSetting::Depth(0), StrengthSetting::Nodes(0)] {
        let settings = PlaySettings {
            first: SideSettings {
                player: PlayerSetting::Engine {
                    binary: EngineBinary::new("/engine"),
                    options: Vec::new(),
                    strength,
                },
                ..SideSettings::default()
            },
            ..PlaySettings::default()
        };
        let store = stored_with(FIRST_PLAYER_KEY, &settings.first);
        assert_eq!(
            PlaySettings::load(&store).replaced,
            vec![SettingName::FirstPlayer]
        );
    }
}

#[test]
fn engine_option_with_empty_or_control_name_is_rejected() {
    let mut setup = engine_setup_mut();
    engine_part(&mut setup).options.push(OptionValue::Check {
        name: " ".into(),
        value: true,
    });
    assert_setup_error(&setup, SetupField::FirstPlayer, SetupProblem::InvalidOption);
    let mut setup = engine_setup_mut();
    engine_part(&mut setup).options.push(OptionValue::Combo {
        name: "Bad\nName".into(),
        value: "x".into(),
    });
    assert_setup_error(&setup, SetupField::FirstPlayer, SetupProblem::InvalidOption);
}
