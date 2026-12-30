use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use kingfisher_domain::game_tree::{StartPosition, Step};
use kingfisher_domain::run_clock::{Millis, Period, TimeControl, Timestamp};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Move, Position};

use crate::remember_choice::{ChoiceStore, MemoryStore};
use crate::run_engine::{
    EngineBinary, EngineError, EngineLauncher, EngineSession, OptionValue, SearchEnd, SearchRequest,
};
use crate::run_jobs::Cancel;

use super::choose_book_start::{choose_book_start, list_book_starts};
use super::choose_book_move::{choose_book_move, polyglot_book_moves};
use super::choose_random::{FixedRandom, RandomSource};
use super::compute_book_hash::polyglot_hash;
use super::create_start;
use super::describe_game::BookFault;
use super::describe_setup::{
    BookSetup, ColourChoice, EnginePlayer, GameSetup, SidePlayer, SideSetup, StartChoice,
    Strength,
};
use super::error::{BookEntryProblem, BookError, SetupProblem};
use super::port::OpeningBookFiles;
use super::remember_settings::{
    BookSettings, ClockSetting, PlaySettings, PlayerSetting, SettingName, SideSettings,
    StrengthSetting,
};
use super::resolve_setup::resolve_setup;
use super::*;

fn timed(initial: u64, increment: u64) -> TimeControl {
    TimeControl::Timed(vec![Period {
        moves: None,
        time: Millis(initial),
        increment: Millis(increment),
    }])
}

fn human_side(name: &str, clock: TimeControl) -> SideSetup {
    SideSetup {
        name: name.into(),
        player: SidePlayer::Person,
        clock,
    }
}

fn engine_side(name: &str, strength: Strength, clock: TimeControl) -> SideSetup {
    SideSetup {
        name: name.into(),
        player: SidePlayer::Engine(EnginePlayer {
            binary: EngineBinary::new("/fake/engine"),
            options: Vec::new(),
            strength,
        }),
        clock,
    }
}

fn game_setup(first: SideSetup, second: SideSetup) -> GameSetup {
    GameSetup {
        first,
        second,
        colours: ColourChoice::FirstWhite,
        start: StartChoice::Standard,
        book: None,
        date: "2026.12.30".into(),
    }
}

fn hvh_setup(clock: TimeControl) -> GameSetup {
    game_setup(human_side("White", clock.clone()), human_side("Black", clock))
}

fn position(fen: &str) -> Chess {
    StartPosition::from_fen(fen).unwrap().position().clone()
}

fn assert_setup_error(setup: &GameSetup, field: SetupField, problem: SetupProblem) {
    let error = setup.validate().unwrap_err();
    assert_eq!(error.field, field);
    assert_eq!(error.problem, problem);
}

#[test]
fn invalid_setup_players_and_clocks_name_the_field() {
    let mut setup = hvh_setup(timed(60_000, 0));
    setup.first.name = "  ".into();
    assert_setup_error(&setup, SetupField::FirstPlayer, SetupProblem::EmptyName);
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
fn invalid_engine_setup_fields_are_named() {
    let mut setup = game_setup(
        engine_side("Engine", Strength::Depth(20), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    );
    {
        let SidePlayer::Engine(engine) = &mut setup.first.player else {
            panic!("engine side expected");
        };
        engine.binary.path = PathBuf::new();
    }
    assert_setup_error(&setup, SetupField::FirstPlayer, SetupProblem::EmptyEnginePath);
    {
        let SidePlayer::Engine(engine) = &mut setup.first.player else {
            panic!("engine side expected");
        };
        engine.binary.path = PathBuf::from("/fake");
        engine.options.push(OptionValue::String {
            name: "Hash".into(),
            value: "a\nb".into(),
        });
    }
    assert_setup_error(&setup, SetupField::FirstPlayer, SetupProblem::InvalidOption);
    {
        let SidePlayer::Engine(engine) = &mut setup.first.player else {
            panic!("engine side expected");
        };
        engine.options.clear();
        engine.strength = Strength::Depth(0);
    }
    assert_setup_error(&setup, SetupField::FirstPlayer, SetupProblem::ZeroStrength);
    {
        let SidePlayer::Engine(engine) = &mut setup.first.player else {
            panic!("engine side expected");
        };
        engine.strength = Strength::Nodes(0);
    }
    assert_eq!(
        setup.validate().unwrap_err().problem,
        SetupProblem::ZeroStrength
    );
    {
        let SidePlayer::Engine(engine) = &mut setup.first.player else {
            panic!("engine side expected");
        };
        engine.strength = Strength::MoveTime(Millis(0));
    }
    assert_eq!(
        setup.validate().unwrap_err().problem,
        SetupProblem::ZeroStrength
    );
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
fn invalid_start_book_and_date_fields_are_named() {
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
    assert_setup_error(&setup, SetupField::OpeningBook, SetupProblem::MissingOpeningBook);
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
    setup.start = StartChoice::Standard;
    assert_setup_error(&setup, SetupField::OpeningBook, SetupProblem::BookIsStartOnly);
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
    setup.book = None;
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
    assert_eq!(content.start.castling_mode(), shakmaty::CastlingMode::Chess960);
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
fn default_settings_convert_to_a_valid_3_plus_2_setup() {
    let settings = PlaySettings::default();
    assert_eq!(settings.colours, ColourChoice::FirstWhite);
    assert_eq!(settings.start, StartChoice::Standard);
    assert_eq!(settings.book, BookSettings::Disabled);
    let setup = settings.to_setup("2026.12.30".into());
    assert!(setup.validate().is_ok());
    assert_eq!(setup.first.name, "Player");
    assert_eq!(
        setup.first.clock,
        timed(180_000, 2_000)
    );
    assert_eq!(setup.date, "2026.12.30");
}

#[test]
fn settings_round_trip_uses_one_key_per_meaning() {
    let mut settings = PlaySettings::default();
    settings.colours = ColourChoice::Random;
    settings.first = SideSettings {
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
    };
    settings.second.clock = ClockSetting::Timed {
        initial_millis: 60_000,
        increment_millis: 0,
    };
    settings.start = StartChoice::Fen(
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1".into(),
    );
    settings.book = BookSettings::Enabled {
        path: PathBuf::from("book.bin"),
        max_plies: 12,
    };
    let store = MemoryStore::new();
    settings.save(&store).unwrap();
    for key in [
        COLOURS_KEY,
        FIRST_PLAYER_KEY,
        SECOND_PLAYER_KEY,
        START_KEY,
        BOOK_KEY,
    ] {
        assert!(store.read(key).is_some(), "{key}");
    }
    let loaded = PlaySettings::load(&store);
    assert_eq!(loaded.settings, settings);
    assert!(loaded.replaced.is_empty());
    let setup = settings.to_setup("2026.12.30".into());
    assert!(setup.validate().is_ok());
    assert_eq!(setup.first.clock, timed(300_000, 3_000));
}

#[test]
fn invalid_stored_setting_is_reported_and_other_keys_survive() {
    let mut settings = PlaySettings::default();
    settings.colours = ColourChoice::FirstBlack;
    settings.second.name = "Alice".into();
    let store = MemoryStore::new();
    settings.save(&store).unwrap();
    store.write(COLOURS_KEY, "{\"bogus\":true}").unwrap();
    store.write(START_KEY, "\"Fen\"".into()).unwrap();
    let loaded = PlaySettings::load(&store);
    assert_eq!(loaded.replaced, vec![SettingName::Colours, SettingName::StartPosition]);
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
        PlaySettings::load(&stored_with(FIRST_PLAYER_KEY, &settings.first)).replaced.as_slice(),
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
    settings.first.name.clear();
    assert_eq!(
        PlaySettings::load(&stored_with(FIRST_PLAYER_KEY, &settings.first)).replaced,
        vec![SettingName::FirstPlayer]
    );
}

fn stored_with<T: serde::Serialize>(key: &str, value: &T) -> MemoryStore {
    let store = MemoryStore::new();
    store
        .write(key, &serde_json::to_string(value).unwrap())
        .unwrap();
    store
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

#[derive(Clone, Default)]
struct FakeBooks {
    text: std::sync::Arc<Mutex<BTreeMap<PathBuf, String>>>,
    binary: std::sync::Arc<Mutex<BTreeMap<PathBuf, Vec<u8>>>>,
}

impl FakeBooks {
    fn with_text(path: &str, content: &str) -> Self {
        let books = Self::default();
        books
            .text
            .lock()
            .unwrap()
            .insert(PathBuf::from(path), content.into());
        books
    }

    fn with_binary(path: &str, bytes: Vec<u8>) -> Self {
        let books = Self::default();
        books
            .binary
            .lock()
            .unwrap()
            .insert(PathBuf::from(path), bytes);
        books
    }
}

impl OpeningBookFiles for FakeBooks {
    fn read_text(&self, path: &std::path::Path) -> Result<String, BookError> {
        let entries = self.text.lock().unwrap();
        entries
            .get(path)
            .cloned()
            .ok_or_else(|| BookError::NotFound(path.to_path_buf()))
    }

    fn polyglot_len(&self, path: &std::path::Path) -> Result<u64, BookError> {
        let entries = self.binary.lock().unwrap();
        entries
            .get(path)
            .map(|bytes| bytes.len() as u64)
            .ok_or_else(|| BookError::NotFound(path.to_path_buf()))
    }

    fn read_polyglot_chunk(
        &self,
        path: &std::path::Path,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, BookError> {
        let entries = self.binary.lock().unwrap();
        let bytes = entries
            .get(path)
            .ok_or_else(|| BookError::NotFound(path.to_path_buf()))?;
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        let end = start.saturating_add(length);
        let slice = bytes.get(start..end).ok_or_else(|| BookError::Io {
            path: path.to_path_buf(),
            source: std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "short book"),
        })?;
        Ok(slice.to_vec())
    }
}

struct NoopLauncher;

impl EngineLauncher for NoopLauncher {
    fn launch(
        &self,
        engine: EngineBinary,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
        Box::pin(async move { Err(EngineError::NotFound(engine.path)) })
    }
}

fn book_setup(path: &str, max_plies: u32) -> BookSetup {
    BookSetup {
        path: PathBuf::from(path),
        max_plies,
    }
}

#[test]
fn pgn_book_selects_a_valid_line_and_honours_fen_tags() {
    let pgn = "[Event \"a\"]\n\n1. e4 e5 2. Nf3 1-0\n\n\
               [Event \"b\"]\n[SetUp \"1\"]\n[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1\"]\n\n1... e5 1/2-1/2\n";
    let books = FakeBooks::with_text("book.pgn", pgn);
    let book = book_setup("book.pgn", 40);
    let starts = list_book_starts(&book, &books).unwrap();
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[0].moves.len(), 3);
    assert_eq!(starts[1].moves.len(), 1);
    let mut random = RandomSource::from_rng(FixedRandom::new([0]));
    let chosen = choose_book_start(&book, &books, &mut random).unwrap();
    assert_eq!(chosen.moves.len(), 3);
    let mut random = RandomSource::from_rng(FixedRandom::new([1]));
    let chosen = choose_book_start(&book, &books, &mut random).unwrap();
    assert_eq!(chosen.moves.len(), 1);
    assert_eq!(
        chosen.start.fen(),
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
    );
}

#[test]
fn pgn_and_epd_books_report_broken_entries_and_empty_files() {
    let book = book_setup("empty.pgn", 40);
    let books = FakeBooks::with_text("empty.pgn", "  \n");
    assert!(matches!(
        list_book_starts(&book, &books),
        Err(BookError::Empty(_))
    ));
    let bad = FakeBooks::with_text("bad.pgn", "[Event \"bad\"]\n\n1. Zz9 1-0\n");
    let error = list_book_starts(&book_setup("bad.pgn", 40), &bad).unwrap_err();
    assert!(matches!(
        error,
        BookError::BrokenEntry { entry: 1, problem: BookEntryProblem::InvalidGame, .. }
    ));
    let no_moves = FakeBooks::with_text("empty-game.pgn", "[Event \"x\"]\n\n*\n");
    assert!(matches!(
        list_book_starts(&book_setup("empty-game.pgn", 40), &no_moves),
        Err(BookError::BrokenEntry { entry: 1, problem: BookEntryProblem::EmptyGame, .. })
    ));
    let epd = FakeBooks::with_text(
        "book.epd",
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\n\nnot a position\n",
    );
    assert!(matches!(
        list_book_starts(&book_setup("book.epd", 40), &epd),
        Err(BookError::BrokenEntry { entry: 3, problem: BookEntryProblem::InvalidFen, .. })
    ));
    let valid_epd = FakeBooks::with_text(
        "valid.epd",
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - bm e4;\n\
         8/8/8/8/8/8/8/K6k w - - 0 1\n",
    );
    assert_eq!(
        list_book_starts(&book_setup("valid.epd", 40), &valid_epd)
            .unwrap()
            .len(),
        2
    );
    let empty_epd = FakeBooks::with_text("empty.epd", "\n \n");
    assert!(matches!(
        list_book_starts(&book_setup("empty.epd", 40), &empty_epd),
        Err(BookError::Empty(_))
    ));
}

#[test]
fn books_of_wrong_format_cannot_be_used_in_the_wrong_role() {
    let books = FakeBooks::default();
    assert!(matches!(
        list_book_starts(&book_setup("book.bin", 40), &books),
        Err(BookError::NoStartPosition(_))
    ));
    assert!(matches!(
        list_book_starts(&book_setup("book.txt", 40), &books),
        Err(BookError::UnsupportedFormat(_))
    ));
    let mut random = RandomSource::from_rng(FixedRandom::new([0]));
    let position = Chess::new();
    assert!(matches!(
        choose_book_move(&book_setup("book.pgn", 40), &position, &books, &mut random),
        Err(BookError::NotPolyglot(_))
    ));
}

fn record(key: u64, move_data: u16, weight: u16) -> [u8; 16] {
    let mut bytes = [0_u8; 16];
    let key_bytes = key.to_be_bytes();
    let move_bytes = move_data.to_be_bytes();
    let weight_bytes = weight.to_be_bytes();
    bytes[..8].copy_from_slice(&key_bytes);
    bytes[8..10].copy_from_slice(&move_bytes);
    bytes[10..12].copy_from_slice(&weight_bytes);
    bytes
}

fn book_bytes(records: &[(u64, u16, u16)]) -> Vec<u8> {
    let mut entries: Vec<[u8; 16]> = records
        .iter()
        .map(|(key, move_data, weight)| record(*key, *move_data, *weight))
        .collect();
    entries.sort_by_key(|bytes| u64::from_be_bytes(bytes[..8].try_into().unwrap()));
    entries.into_iter().flatten().collect()
}

fn move_data(from: u8, to: u8, promotion: u8) -> u16 {
    u16::from(to) | (u16::from(from) << 6) | (u16::from(promotion) << 12)
}

#[test]
fn polyglot_hash_matches_the_known_start_position() {
    assert_eq!(polyglot_hash(&Chess::new()), 0x463b_9618_1691_fc9c);
    let after_e4 = position("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1");
    assert_ne!(polyglot_hash(&after_e4), polyglot_hash(&Chess::new()));
    let no_castling = position("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1");
    assert_ne!(polyglot_hash(&no_castling), polyglot_hash(&Chess::new()));
    let after_e4_ep = position("rnbqkbnr/pppp1ppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1");
    assert_ne!(polyglot_hash(&after_e4_ep), polyglot_hash(&after_e4));
}

#[test]
fn polyglot_book_returns_weighted_legal_moves_by_binary_search() {
    let start = polyglot_hash(&Chess::new());
    let after_e4 = polyglot_hash(&position(
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
    ));
    let mut records = Vec::new();
    for index in 0..50_u64 {
        records.push((index * 7 + 1, move_data(12, 28, 0), 1));
    }
    if start < 100 {
        records.clear();
    }
    records.push((start, move_data(12, 28, 0), 3));
    records.push((start, move_data(11, 27, 0), 1));
    records.push((after_e4, move_data(12, 28, 0), 1));
    let books = FakeBooks::with_binary("book.bin", book_bytes(&records));
    let moves = polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &books).unwrap();
    assert_eq!(moves.len(), 2);
    assert_eq!(moves[0].weight, 3);
    let mut random = RandomSource::from_rng(FixedRandom::new([0]));
    let chosen = choose_book_move(
        &book_setup("book.bin", 40),
        &Chess::new(),
        &books,
        &mut random,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        chosen,
        "e2e4".parse::<UciMove>().unwrap().to_move(&Chess::new()).unwrap()
    );
    let mut random = RandomSource::from_rng(FixedRandom::new([3]));
    let other = choose_book_move(
        &book_setup("book.bin", 40),
        &Chess::new(),
        &books,
        &mut random,
    )
    .unwrap()
    .unwrap();
    assert_ne!(chosen, other);
}

#[test]
fn polyglot_book_reports_empty_wrong_size_broken_and_illegal_entries() {
    let book = book_setup("book.bin", 40);
    let empty = FakeBooks::with_binary("book.bin", Vec::new());
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &empty),
        Err(BookError::Empty(_))
    ));
    let wrong_size = FakeBooks::with_binary("book.bin", vec![0_u8; 17]);
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &wrong_size),
        Err(BookError::PolyglotSize { size: 17, .. })
    ));
    let start = polyglot_hash(&Chess::new());
    let illegal = FakeBooks::with_binary(
        "book.bin",
        book_bytes(&[(start, move_data(12, 36, 0), 1)]),
    );
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &illegal),
        Err(BookError::IllegalMove { entry: 1, .. })
    ));
    let bad_promo = FakeBooks::with_binary(
        "book.bin",
        book_bytes(&[(start, move_data(12, 28, 9), 1)]),
    );
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &bad_promo),
        Err(BookError::BrokenEntry {
            problem: BookEntryProblem::InvalidPromotion,
            ..
        })
    ));
    let missing = FakeBooks::default();
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("missing.bin"), &Chess::new(), &missing),
        Err(BookError::NotFound(_))
    ));
    let _ = book;
}

#[test]
fn polyglot_record_decodes_rook_square_castling_and_zero_weights() {
    let position = position("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1");
    let key = polyglot_hash(&position);
    let books = FakeBooks::with_binary(
        "castle.bin",
        book_bytes(&[(key, move_data(60, 56, 0), 0), (key, move_data(60, 63, 0), 0)]),
    );
    let moves = polyglot_book_moves(std::path::Path::new("castle.bin"), &position, &books).unwrap();
    assert_eq!(moves.len(), 2);
    assert_eq!(moves[0].mv, "e8a8".parse::<UciMove>().unwrap().to_move(&position).unwrap());
    let mut random = RandomSource::from_rng(FixedRandom::new([1]));
    let chosen = choose_book_move(
        &book_setup("castle.bin", 40),
        &position,
        &books,
        &mut random,
    )
    .unwrap()
    .unwrap();
    assert_eq!(chosen, "e8h8".parse::<UciMove>().unwrap().to_move(&position).unwrap());
}

#[test]
fn book_faults_are_compact_and_clear() {
    let path = PathBuf::from("book.bin");
    assert!(matches!(
        BookFault::from(BookError::NotFound(path.clone())),
        BookFault::Missing(_)
    ));
    assert!(matches!(
        BookFault::from(BookError::Empty(path.clone())),
        BookFault::Empty(_)
    ));
    assert!(matches!(
        BookFault::from(BookError::BrokenEntry {
            path: path.clone(),
            entry: 2,
            problem: BookEntryProblem::InvalidRecord,
        }),
        BookFault::Broken { entry: 2, .. }
    ));
    assert!(matches!(
        BookFault::from(BookError::IllegalMove {
            path: path.clone(),
            entry: 3,
        }),
        BookFault::IllegalMove { entry: 3, .. }
    ));
    assert!(matches!(
        BookFault::from(BookError::PolyglotSize { path, size: 1 }),
        BookFault::Broken { entry: 0, .. }
    ));
}

#[derive(Clone)]
struct FakeEngine {
    shared: std::sync::Arc<FakeShared>,
}

struct FakeShared {
    state: Mutex<FakeState>,
    started: tokio::sync::Notify,
}

struct FakeState {
    launches: usize,
    launch_results: std::collections::VecDeque<Result<(), EngineError>>,
    configure_results: std::collections::VecDeque<Result<(), EngineError>>,
    searches: std::collections::VecDeque<FakeSearch>,
    requests: Vec<SearchRequest>,
    configured: Vec<Vec<OptionValue>>,
    binaries: Vec<EngineBinary>,
    closed: usize,
    cancelled: usize,
}

enum FakeSearch {
    Immediate(Result<SearchEnd, EngineError>),
    Wait(tokio::sync::oneshot::Receiver<Result<SearchEnd, EngineError>>),
    WaitCancel(Result<SearchEnd, EngineError>),
    WaitCancelError(EngineError),
}

impl FakeEngine {
    fn new() -> Self {
        Self {
            shared: std::sync::Arc::new(FakeShared {
                state: Mutex::new(FakeState {
                    launches: 0,
                    launch_results: std::collections::VecDeque::new(),
                    configure_results: std::collections::VecDeque::new(),
                    searches: std::collections::VecDeque::new(),
                    requests: Vec::new(),
                    configured: Vec::new(),
                    binaries: Vec::new(),
                    closed: 0,
                    cancelled: 0,
                }),
                started: tokio::sync::Notify::new(),
            }),
        }
    }

    fn push_search(&self, search: FakeSearch) {
        self.shared.state.lock().unwrap().searches.push_back(search);
    }

    fn push_launch(&self, result: Result<(), EngineError>) {
        self.shared.state.lock().unwrap().launch_results.push_back(result);
    }

    fn push_configure(&self, result: Result<(), EngineError>) {
        self.shared
            .state
            .lock()
            .unwrap()
            .configure_results
            .push_back(result);
    }

    fn requests(&self) -> Vec<SearchRequest> {
        self.shared.state.lock().unwrap().requests.clone()
    }

    fn launch_count(&self) -> usize {
        self.shared.state.lock().unwrap().launches
    }

    fn configured_options(&self) -> Vec<Vec<OptionValue>> {
        self.shared.state.lock().unwrap().configured.clone()
    }

    fn closed_count(&self) -> usize {
        self.shared.state.lock().unwrap().closed
    }

    fn cancelled_count(&self) -> usize {
        self.shared.state.lock().unwrap().cancelled
    }

    async fn wait_searches(&self, count: usize) {
        loop {
            let notified = self.shared.started.notified();
            if self.shared.state.lock().unwrap().requests.len() >= count {
                return;
            }
            notified.await;
        }
    }

    fn arc(self) -> Arc<dyn EngineLauncher> {
        Arc::new(self)
    }
}

impl EngineLauncher for FakeEngine {
    fn launch(
        &self,
        engine: EngineBinary,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
        let shared = std::sync::Arc::clone(&self.shared);
        Box::pin(async move {
            let result = {
                let mut state = shared.state.lock().unwrap();
                state.launches += 1;
                state.binaries.push(engine);
                state.launch_results.pop_front().unwrap_or(Ok(()))
            };
            result?;
            Ok(Box::new(FakeSession {
                shared,
                description: crate::run_engine::EngineDescription {
                    name: "Fake".into(),
                    author: "Test".into(),
                    options: Vec::new(),
                },
                log: crate::run_engine::EngineLog::new(16),
            }) as Box<dyn EngineSession>)
        })
    }
}

struct FakeSession {
    shared: std::sync::Arc<FakeShared>,
    description: crate::run_engine::EngineDescription,
    log: crate::run_engine::EngineLog,
}

impl EngineSession for FakeSession {
    fn description(&self) -> &crate::run_engine::EngineDescription {
        &self.description
    }

    fn configure<'a>(
        &'a mut self,
        options: &'a [OptionValue],
    ) -> BoxFuture<'a, Result<(), EngineError>> {
        let shared = std::sync::Arc::clone(&self.shared);
        let options = options.to_vec();
        Box::pin(async move {
            let mut state = shared.state.lock().unwrap();
            state.configured.push(options);
            state.configure_results.pop_front().unwrap_or(Ok(()))
        })
    }

    fn search<'a>(
        &'a mut self,
        request: SearchRequest,
        cancel: Cancel,
        _on_line: crate::run_engine::LineSink,
    ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
        let shared = std::sync::Arc::clone(&self.shared);
        Box::pin(async move {
            let search = {
                let mut state = shared.state.lock().unwrap();
                state.requests.push(request);
                state.searches.pop_front().unwrap_or(FakeSearch::Immediate(Ok(
                    SearchEnd {
                        best_move: None,
                        ponder: None,
                    },
                )))
            };
            shared.started.notify_waiters();
            match search {
                FakeSearch::Immediate(result) => result,
                FakeSearch::Wait(receiver) => receiver.await.unwrap_or(Err(EngineError::Silent)),
                FakeSearch::WaitCancel(result) => {
                    cancel.cancelled().await;
                    shared.state.lock().unwrap().cancelled += 1;
                    result
                }
                FakeSearch::WaitCancelError(error) => {
                    cancel.cancelled().await;
                    shared.state.lock().unwrap().cancelled += 1;
                    Err(error)
                }
            }
        })
    }

    fn log(&self) -> crate::run_engine::EngineLog {
        self.log.clone()
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        let shared = std::sync::Arc::clone(&self.shared);
        Box::pin(async move {
            shared.state.lock().unwrap().closed += 1;
        })
    }
}

fn uci(text: &str) -> UciMove {
    text.parse().unwrap()
}

fn start_move(text: &str) -> Move {
    uci(text).to_move(&Chess::new()).unwrap()
}

fn current_position(game: &PlayGame) -> Chess {
    let tree = game.tree();
    let mut position = tree.start().position().clone();
    for id in tree.main_line() {
        if let Some(Step::Move(mv)) = tree.node(id).and_then(|node| node.step()) {
            position = position.clone().play(mv).unwrap();
        }
    }
    position
}

fn play(game: &mut PlayGame, text: &str, now: Timestamp) -> GameUpdate {
    let position = current_position(game);
    let mv = uci(text).to_move(&position).unwrap();
    game.make_move(mv, now).unwrap()
}

fn move_at(fen: &str, text: &str) -> Move {
    uci(text)
        .to_move(&position(fen))
        .unwrap()
}

fn deps(
    launcher: Arc<dyn EngineLauncher>,
    books: Arc<FakeBooks>,
    seed: u64,
) -> PlayDeps {
    PlayDeps::new(
        launcher,
        Arc::new(books.as_ref().clone()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(seed),
    )
}

async fn hvh_game(setup: GameSetup, now: Timestamp) -> PlayGame {
    let engine = NoopLauncher;
    let books = FakeBooks::default();
    let deps = PlayDeps::new(
        Arc::new(engine),
        Arc::new(books),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    PlayGame::start(setup, deps, now).await.unwrap()
}

fn search_result(best: Option<&str>) -> SearchEnd {
    SearchEnd {
        best_move: best.map(start_move),
        ponder: None,
    }
}

fn only_event(events: &[GameEvent]) -> &GameEvent {
    assert_eq!(events.len(), 1);
    &events[0]
}

fn tag(game: &PlayGame, name: &str) -> Option<String> {
    game.tree()
        .tags()
        .iter()
        .find(|item| item.name == name)
        .map(|item| item.value.clone())
}

fn tree_tags(game: &PlayGame) -> Vec<(String, String)> {
    game.tree()
        .tags()
        .iter()
        .map(|item| (item.name.clone(), item.value.clone()))
        .collect()
}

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
    let mut game = PlayGame::prepare(setup, deps).await.unwrap();
    assert_eq!(game.state(), &GameState::SettingUp);
    assert!(matches!(
        game.make_move(start_move("e2e4"), Timestamp(1)),
        Err(PlayError::NotStarted)
    ));
    assert!(matches!(game.tick(Timestamp(1)), Err(PlayError::NotStarted)));
    assert!(matches!(game.abort(), Err(PlayError::NotStarted)));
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
    assert_eq!(
        game.clock_times(Timestamp(0)).white,
        Some(Millis(60_000))
    );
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
    assert_eq!(game.clock_times(Timestamp(1_100)).white, Some(Millis(60_900)));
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
    let update = game.make_move(start_move("e2e4"), Timestamp(1_000)).unwrap();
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
    assert!(matches!(game.tick(Timestamp(1_001)), Err(PlayError::GameOver)));
}

#[tokio::test]
async fn movement_after_over_and_wrong_state_inputs_are_typed_errors() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    assert!(matches!(
        game.tick(Timestamp(1_000)),
        Ok(ref update) if update.events.is_empty()
    ));
    game.resign(Color::White).unwrap();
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

async fn hvh_game_begin(setup: &GameSetup) -> PlayGame {
    let engine = NoopLauncher;
    let books = FakeBooks::default();
    let deps = PlayDeps::new(
        Arc::new(engine),
        Arc::new(books),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let mut game = PlayGame::prepare(setup.clone(), deps).await.unwrap();
    let _ = game.begin(Timestamp(0)).unwrap();
    game
}

#[tokio::test]
async fn threefold_and_fifty_move_draws_are_claimed_by_the_side_to_move() {
    let mut game = hvh_game(hvh_setup(timed(600_000, 0)), Timestamp(0)).await;
    for text in ["g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8"] {
        play(&mut game, text, Timestamp(0));
    }
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert_eq!(game.claimable_draw(), Some(DrawReason::ThreefoldRepetition));
    assert!(matches!(
        game.claim_draw(Color::Black),
        Err(PlayError::NotSideToMove { side: Color::Black })
    ));
    let update = game.claim_draw(Color::White).unwrap();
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
    game.make_move(move_at("4k3/8/8/8/8/8/8/4KR2 w - - 99 1", "f1f2"), Timestamp(0))
        .unwrap();
    assert_eq!(game.claimable_draw(), Some(DrawReason::FiftyMoveRule));
    game.claim_draw(Color::Black).unwrap();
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
    game.offer_draw(Color::White).unwrap();
    assert!(matches!(
        game.offer_draw(Color::Black),
        Err(PlayError::DrawOfferPending)
    ));
    assert!(matches!(
        game.accept_draw(Color::White),
        Err(PlayError::CannotAcceptOwnDrawOffer)
    ));
    game.accept_draw(Color::Black).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::Draw(DrawReason::Agreement))
    );
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    assert!(matches!(
        game.accept_draw(Color::Black),
        Err(PlayError::NoDrawOffer)
    ));
    game.resign(Color::Black).unwrap();
    assert_eq!(
        game.state(),
        &GameState::Over(GameResult::WhiteWins(WinReason::Resignation))
    );
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    game.abort().unwrap();
    assert_eq!(game.state(), &GameState::Over(GameResult::Aborted));
    assert_eq!(tag(&game, "Result").as_deref(), Some("*"));
    assert_eq!(tag(&game, "Termination").as_deref(), Some("Abandoned"));
}

#[tokio::test]
async fn a_move_declines_a_pending_draw_offer() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 0)), Timestamp(0)).await;
    play(&mut game, "e2e4", Timestamp(0));
    game.offer_draw(Color::Black).unwrap();
    play(&mut game, "e7e5", Timestamp(0));
    assert!(matches!(
        game.accept_draw(Color::White),
        Err(PlayError::NoDrawOffer)
    ));
}

#[tokio::test]
async fn premoves_play_after_the_opponent_move_and_illegal_ones_are_reported() {
    let mut game = hvh_game(hvh_setup(timed(60_000, 1_000)), Timestamp(0)).await;
    game.set_premove(uci("e7e5")).unwrap();
    assert_eq!(game.premove(), Some(uci("e7e5")));
    let update = game.make_move(start_move("e2e4"), Timestamp(100)).unwrap();
    assert_eq!(update.events.len(), 2);
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::White));
    assert_eq!(game.premove(), None);
    let tree = game.tree();
    assert_eq!(tree.main_line().count(), 3);
    assert_eq!(game.clock_times(Timestamp(100)).black, Some(Millis(61_000)));
    game.set_premove(uci("e7e4")).unwrap();
    let update = game.make_move(start_move("d2d4"), Timestamp(200)).unwrap();
    assert_eq!(
        update.events,
        vec![
            GameEvent::MovePlayed {
                side: Color::White,
                mv: start_move("d2d4"),
                san: "d4".into(),
            },
            GameEvent::PremoveRejected { premove: uci("e7e4") },
        ]
    );
    assert_eq!(game.state(), &GameState::WhoseTurn(Color::Black));
    assert!(matches!(
        game.cancel_premove(),
        Err(PlayError::NoPremove)
    ));
    game.set_premove(uci("e7e5")).unwrap();
    game.cancel_premove().unwrap();
    assert_eq!(game.premove(), None);
    assert!(matches!(
        game.set_premove(UciMove::Null),
        Err(PlayError::InvalidPremove)
    ));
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
    let update = game
        .take_back(Takeback::ToPly(2), Timestamp(100))
        .unwrap();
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
    game.make_move(start_move("e2e4"), Timestamp(u64::MAX)).unwrap();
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
    let mut game = PlayGame::start(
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
