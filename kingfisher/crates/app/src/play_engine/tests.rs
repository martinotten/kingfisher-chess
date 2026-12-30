#![allow(
    clippy::cognitive_complexity,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::too_many_lines,
    reason = "tests run engine and book jobs and walk whole setup and game sequences"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::run_clock::{ChessClock, ClockError, Millis, Period, TimeControl, Timestamp};
use futures_util::future::BoxFuture;
use kingfisher_domain::game_tree::{StartPosition, Step};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Move, Position};

use crate::remember_choice::{ChoiceStore, MemoryStore};
use crate::run_engine::{
    BestMove, EngineBinary, EngineError, EngineLauncher, EngineSession, OptionValue, SearchEnd,
    SearchLimit, SearchRequest,
};
use crate::run_jobs::Cancel;

use super::choose_book_move::{choose_book_move, polyglot_book_moves};
use super::choose_book_start::{choose_book_start, list_book_starts};
use super::choose_random::RandomSource;
use super::compute_book_hash::polyglot_hash;
use super::create_start;
use super::describe_game::BookFault;
use super::describe_setup::{
    BookSetup, ColourChoice, EnginePlayer, GameSetup, SidePlayer, SideSetup, StartChoice, Strength,
};
use super::error::{BookEntryProblem, BookError, SetupProblem};
use super::port::OpeningBookFiles;
use super::remember_settings::{
    BookSettings, ClockSetting, PlaySettings, PlayerSetting, SettingName, SideSettings,
    StrengthSetting,
};
use super::resolve_setup::resolve_setup;
use super::*;

struct FixedRandom {
    words: std::collections::VecDeque<u64>,
}

impl FixedRandom {
    fn new(words: impl IntoIterator<Item = u64>) -> Self {
        Self {
            words: words.into_iter().collect(),
        }
    }
}

impl rand::RngCore for FixedRandom {
    fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }

    fn next_u64(&mut self) -> u64 {
        self.words.pop_front().unwrap_or(0)
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        for chunk in dest.chunks_mut(8) {
            let bytes = self.next_u64().to_le_bytes();
            for (slot, byte) in chunk.iter_mut().zip(bytes) {
                *slot = byte;
            }
        }
    }

    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand::Error> {
        self.fill_bytes(dest);
        Ok(())
    }
}

struct TestGame {
    game: PlayGame,
    events: GameEvents,
}

impl TestGame {
    async fn start(setup: GameSetup, deps: PlayDeps, now: Timestamp) -> Result<Self, PlayError> {
        let (game, events) = crate::play_engine::PlayGame::start(setup, deps, now).await?;
        Ok(Self { game, events })
    }

    async fn prepare(setup: GameSetup, deps: PlayDeps) -> Result<Self, PlayError> {
        let (game, events) = crate::play_engine::PlayGame::prepare(setup, deps).await?;
        Ok(Self { game, events })
    }

    async fn next_background(&mut self) -> Option<BackgroundEvent> {
        next_event(&mut self.events).await
    }

    async fn close(self) {
        self.game.close().await;
    }
}

impl std::ops::Deref for TestGame {
    type Target = PlayGame;

    fn deref(&self) -> &Self::Target {
        &self.game
    }
}

impl std::ops::DerefMut for TestGame {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.game
    }
}

async fn next_event(events: &mut GameEvents) -> Option<BackgroundEvent> {
    match tokio::time::timeout(std::time::Duration::from_secs(5), events.next()).await {
        Ok(event) => event,
        Err(_) => panic!("event stream stalled"),
    }
}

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
    game_setup(
        human_side("White", clock.clone()),
        human_side("Black", clock),
    )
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

fn engine_setup_mut() -> GameSetup {
    game_setup(
        engine_side("Engine", Strength::Depth(20), timed(60_000, 0)),
        human_side("Human", timed(60_000, 0)),
    )
}

fn engine_part(setup: &mut GameSetup) -> &mut EnginePlayer {
    match &mut setup.first.player {
        SidePlayer::Engine(engine) => engine,
        SidePlayer::Person => panic!("engine side expected"),
    }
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
fn default_settings_convert_to_a_valid_3_plus_2_setup() {
    let settings = PlaySettings::default();
    assert_eq!(settings.colours, ColourChoice::FirstWhite);
    assert_eq!(settings.start, StartChoice::Standard);
    assert_eq!(settings.book, BookSettings::Disabled);
    let setup = settings.to_setup("2026.12.30".into());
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

fn engine_side_with(strength: StrengthSetting) -> SideSettings {
    SideSettings {
        player: PlayerSetting::Engine {
            binary: EngineBinary::new("/engine"),
            options: Vec::new(),
            strength,
        },
        ..SideSettings::default()
    }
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

struct ShortChunkBooks;

impl OpeningBookFiles for ShortChunkBooks {
    fn read_text(&self, _path: &std::path::Path) -> Result<String, BookError> {
        Err(BookError::Empty(PathBuf::new()))
    }

    fn polyglot_len(&self, _path: &std::path::Path) -> Result<u64, BookError> {
        Ok(16)
    }

    fn read_polyglot_chunk(
        &self,
        _path: &std::path::Path,
        _offset: u64,
        _length: usize,
    ) -> Result<Vec<u8>, BookError> {
        Ok(vec![0; 4])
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
fn pgn_books_report_broken_entries_and_empty_files() {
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
        BookError::BrokenEntry {
            entry: 1,
            problem: BookEntryProblem::InvalidGame,
            ..
        }
    ));
    let no_moves = FakeBooks::with_text("empty-game.pgn", "[Event \"x\"]\n\n*\n");
    assert!(matches!(
        list_book_starts(&book_setup("empty-game.pgn", 40), &no_moves),
        Err(BookError::BrokenEntry {
            entry: 1,
            problem: BookEntryProblem::EmptyGame,
            ..
        })
    ));
}

#[test]
fn epd_books_parse_lines_and_report_broken_lines() {
    let epd = FakeBooks::with_text(
        "book.epd",
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1\n\nnot a position\n",
    );
    assert!(matches!(
        list_book_starts(&book_setup("book.epd", 40), &epd),
        Err(BookError::BrokenEntry {
            entry: 3,
            problem: BookEntryProblem::InvalidFen,
            ..
        })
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
    // Published test position of the Polyglot book format.
    let published_ep = position("rnbqkbnr/p1pppppp/8/8/PpP4P/8/1P1PPPP1/RNBQKBNR b KQkq c3 0 3");
    assert_eq!(polyglot_hash(&published_ep), 0x3c81_23ea_7b06_7637);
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
    let moves =
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &books).unwrap();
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
        "e2e4"
            .parse::<UciMove>()
            .unwrap()
            .to_move(&Chess::new())
            .unwrap()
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
fn polyglot_book_reports_empty_and_wrong_size_files() {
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
    let missing = FakeBooks::default();
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("missing.bin"), &Chess::new(), &missing),
        Err(BookError::NotFound(_))
    ));
    let short = ShortChunkBooks;
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("short.bin"), &Chess::new(), &short),
        Err(BookError::BrokenEntry {
            problem: BookEntryProblem::InvalidRecord,
            ..
        })
    ));
}

#[test]
fn polyglot_book_reports_illegal_and_malformed_entries() {
    let start = polyglot_hash(&Chess::new());
    let illegal =
        FakeBooks::with_binary("book.bin", book_bytes(&[(start, move_data(12, 36, 0), 1)]));
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &illegal),
        Err(BookError::IllegalMove { entry: 1, .. })
    ));
    let bad_promo =
        FakeBooks::with_binary("book.bin", book_bytes(&[(start, move_data(12, 28, 9), 1)]));
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &bad_promo),
        Err(BookError::BrokenEntry {
            problem: BookEntryProblem::InvalidPromotion,
            ..
        })
    ));
    let second = FakeBooks::with_binary(
        "book.bin",
        book_bytes(&[
            (0, move_data(12, 28, 0), 1),
            (start, move_data(12, 36, 0), 1),
        ]),
    );
    assert!(matches!(
        polyglot_book_moves(std::path::Path::new("book.bin"), &Chess::new(), &second),
        Err(BookError::IllegalMove { entry: 2, .. })
    ));
}

#[test]
fn polyglot_record_decodes_rook_square_castling_and_zero_weights() {
    let position = position("r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1");
    let key = polyglot_hash(&position);
    let books = FakeBooks::with_binary(
        "castle.bin",
        book_bytes(&[
            (key, move_data(60, 56, 0), 0),
            (key, move_data(60, 63, 0), 0),
        ]),
    );
    let moves = polyglot_book_moves(std::path::Path::new("castle.bin"), &position, &books).unwrap();
    assert_eq!(moves.len(), 2);
    assert_eq!(
        moves[0].mv,
        "e8a8"
            .parse::<UciMove>()
            .unwrap()
            .to_move(&position)
            .unwrap()
    );
    let mut random = RandomSource::from_rng(FixedRandom::new([1]));
    let chosen = choose_book_move(
        &book_setup("castle.bin", 40),
        &position,
        &books,
        &mut random,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        chosen,
        "e8h8"
            .parse::<UciMove>()
            .unwrap()
            .to_move(&position)
            .unwrap()
    );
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
        BookFault::from(BookError::IllegalMove { path, entry: 3 }),
        BookFault::IllegalMove { entry: 3, .. }
    ));
}

#[test]
fn broken_book_faults_keep_the_entry_number() {
    let path = PathBuf::from("book.bin");
    assert!(matches!(
        BookFault::from(BookError::BrokenEntry {
            path,
            entry: 2,
            problem: BookEntryProblem::InvalidRecord,
        }),
        BookFault::Broken { entry: 2, .. }
    ));
    assert!(matches!(
        BookFault::from(BookError::PolyglotSize {
            path: PathBuf::from("other.bin"),
            size: 1,
        }),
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
    close_hangs: bool,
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
                    close_hangs: false,
                }),
                started: tokio::sync::Notify::new(),
            }),
        }
    }

    fn push_search(&self, search: FakeSearch) {
        self.shared.state.lock().unwrap().searches.push_back(search);
    }

    fn push_launch(&self, result: Result<(), EngineError>) {
        self.shared
            .state
            .lock()
            .unwrap()
            .launch_results
            .push_back(result);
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

    fn hang_close(&self) {
        self.shared.state.lock().unwrap().close_hangs = true;
    }

    async fn wait_searches(&self, count: usize) {
        let wait = self.wait_for_searches(count);
        if tokio::time::timeout(std::time::Duration::from_secs(5), wait)
            .await
            .is_err()
        {
            panic!("engine did not start {count} searches");
        }
    }

    async fn wait_for_searches(&self, count: usize) {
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
                state
                    .searches
                    .pop_front()
                    .unwrap_or(FakeSearch::Immediate(Ok(SearchEnd {
                        best_move: BestMove::None,
                        ponder: None,
                    })))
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
            let hangs = shared.state.lock().unwrap().close_hangs;
            if hangs {
                std::future::pending::<()>().await;
                return;
            }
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
    uci(text).to_move(&position(fen)).unwrap()
}

fn deps(launcher: Arc<dyn EngineLauncher>, books: Arc<FakeBooks>, seed: u64) -> PlayDeps {
    PlayDeps::new(
        launcher,
        books,
        tokio::runtime::Handle::current(),
        RandomSource::seeded(seed),
    )
}

async fn hvh_game(setup: GameSetup, now: Timestamp) -> TestGame {
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    TestGame::start(setup, deps, now).await.unwrap()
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

async fn hvh_game_begin(setup: &GameSetup) -> TestGame {
    let engine = NoopLauncher;
    let books = FakeBooks::default();
    let deps = PlayDeps::new(
        Arc::new(engine),
        Arc::new(books),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let mut game = TestGame::prepare(setup.clone(), deps).await.unwrap();
    let _ = game.begin(Timestamp(0)).unwrap();
    game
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

fn search_end(best: Option<Move>) -> SearchEnd {
    SearchEnd {
        best_move: match best {
            Some(mv) => BestMove::Move(mv),
            None => BestMove::None,
        },
        ponder: None,
    }
}

fn stale_reply(token: SearchToken, mv: Move) -> BackgroundEvent {
    BackgroundEvent::Engine(EngineReply {
        side: Color::Black,
        token,
        result: Ok(search_end(Some(mv))),
    })
}

fn engine_deps(engine: &FakeEngine, books: Arc<FakeBooks>, seed: u64) -> PlayDeps {
    deps(engine.clone().arc(), books, seed)
}

fn clock_engine_setup(options: Vec<OptionValue>) -> (GameSetup, Vec<OptionValue>) {
    let mut setup = game_setup(
        engine_side("Engine", Strength::TimeControl, timed(60_000, 1_000)),
        human_side("Human", timed(30_000, 500)),
    );
    if let SidePlayer::Engine(engine_side) = &mut setup.first.player {
        engine_side.options = options.clone();
    }
    (setup, options)
}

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

fn assert_clock_request(limit: SearchLimit) {
    let SearchLimit::Clock(clock) = limit else {
        panic!("clock limit expected");
    };
    assert_eq!(clock.white, std::time::Duration::from_millis(60_000));
    assert_eq!(clock.black, std::time::Duration::from_millis(30_000));
    assert_eq!(
        clock.white_increment,
        std::time::Duration::from_millis(1_000)
    );
    assert_eq!(clock.black_increment, std::time::Duration::from_millis(500));
    assert_eq!(clock.moves_to_go, None);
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

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize
    }

    fn pick(&mut self, bound: usize) -> usize {
        if bound == 0 { 0 } else { self.next() % bound }
    }
}

fn long_game_moves(plies: usize) -> Vec<Move> {
    use std::collections::HashMap;
    let mut position = Chess::new();
    let mut counts: HashMap<String, u32> = HashMap::new();
    counts.insert(super::check_game_end::key_of(&position), 1);
    let mut rng = Lcg(42);
    let mut chosen = Vec::new();
    for _ in 0..plies {
        let legal: Vec<Move> = position.legal_moves().into_iter().collect();
        let candidates: Vec<Move> = legal
            .iter()
            .copied()
            .filter(|mv| is_safe_long_move(&position, *mv, &counts))
            .collect();
        let pool = if candidates.is_empty() {
            legal
        } else {
            candidates
        };
        let mv = pool[rng.pick(pool.len())];
        let next = position.clone().play(mv).unwrap();
        let key = super::check_game_end::key_of(&next);
        let count = counts.entry(key).or_insert(0);
        *count += 1;
        position = next;
        chosen.push(mv);
    }
    chosen
}

fn is_safe_long_move(
    position: &Chess,
    mv: Move,
    counts: &std::collections::HashMap<String, u32>,
) -> bool {
    if mv.is_capture() {
        return false;
    }
    let next = position.clone().play(mv).unwrap();
    if next.is_checkmate() || next.is_stalemate() || next.is_insufficient_material() {
        return false;
    }
    if position.halfmoves() >= 80 && !mv.is_zeroing() {
        return false;
    }
    if next.halfmoves() >= 150 {
        return false;
    }
    let key = super::check_game_end::key_of(&next);
    counts.get(&key).copied().unwrap_or(0) < 4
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
    assert_eq!(super::compute_book_hash::key_at(781), 0);
    assert_eq!(super::compute_book_hash::key_at(0), 0x9d39_247e_3377_6d41);
}

#[test]
fn book_faults_map_every_io_error_variant() {
    let path = PathBuf::from("book.bin");
    for error in [
        BookError::IsDirectory(path.clone()),
        BookError::NotAFile(path.clone()),
        BookError::PermissionDenied(path.clone()),
        BookError::NotUtf8(path.clone()),
        BookError::UnsupportedFormat(path.clone()),
        BookError::Io {
            path,
            source: std::io::Error::other("x"),
        },
    ] {
        assert!(matches!(BookFault::from(error), BookFault::Unreadable(_)));
    }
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
        let setup = settings.to_setup("2026.12.30".into());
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
fn polyglot_book_without_a_matching_key_returns_no_moves() {
    let start = polyglot_hash(&Chess::new());
    let below = FakeBooks::with_binary(
        "low.bin",
        book_bytes(&[(1, move_data(12, 28, 0), 1), (2, move_data(12, 28, 0), 1)]),
    );
    assert!(
        polyglot_book_moves(std::path::Path::new("low.bin"), &Chess::new(), &below)
            .unwrap()
            .is_empty()
    );
    let straddle = FakeBooks::with_binary(
        "straddle.bin",
        book_bytes(&[
            (1, move_data(12, 28, 0), 1),
            (u64::MAX, move_data(12, 28, 0), 1),
        ]),
    );
    assert!(
        polyglot_book_moves(
            std::path::Path::new("straddle.bin"),
            &Chess::new(),
            &straddle
        )
        .unwrap()
        .is_empty()
    );
    assert!(start > 1);
}

#[test]
fn polyglot_promotions_decode_to_all_four_pieces() {
    let pawn_position = position("4k3/P7/8/8/8/8/8/4K3 w - - 0 1");
    let key = polyglot_hash(&pawn_position);
    let from = 48_u8;
    let to = 56_u8;
    let books = FakeBooks::with_binary(
        "promo.bin",
        book_bytes(&[
            (key, move_data(from, to, 1), 1),
            (key, move_data(from, to, 2), 1),
            (key, move_data(from, to, 3), 1),
            (key, move_data(from, to, 4), 1),
        ]),
    );
    let moves =
        polyglot_book_moves(std::path::Path::new("promo.bin"), &pawn_position, &books).unwrap();
    assert_eq!(moves.len(), 4);
    let mut random = RandomSource::from_rng(FixedRandom::new([0]));
    assert!(super::choose_book_move::select_weighted(&[], &mut random).is_none());
    let chosen: Vec<Move> = (0..4)
        .map(|index| {
            let mut random = RandomSource::from_rng(FixedRandom::new([index]));
            super::choose_book_move::select_weighted(&moves, &mut random).unwrap()
        })
        .collect();
    assert_eq!(chosen.len(), 4);
    assert_ne!(chosen[0], chosen[1]);
}

#[test]
fn pgn_book_reports_invalid_fen_and_null_move_entries() {
    let bad_fen = FakeBooks::with_text(
        "bad-fen.pgn",
        "[SetUp \"1\"]\n[FEN \"not a fen\"]\n\n1. e4 *\n",
    );
    assert!(matches!(
        list_book_starts(&book_setup("bad-fen.pgn", 40), &bad_fen),
        Err(BookError::BrokenEntry {
            problem: BookEntryProblem::InvalidFen,
            ..
        })
    ));
    let null_move = FakeBooks::with_text("null.pgn", "[Event \"x\"]\n\n1. -- *\n");
    assert!(matches!(
        list_book_starts(&book_setup("null.pgn", 40), &null_move),
        Err(BookError::BrokenEntry {
            entry: 1,
            problem: BookEntryProblem::NonMoveStep,
            ..
        })
    ));
    let null_second = FakeBooks::with_text(
        "null2.pgn",
        "[Event \"ok\"]\n\n1. e4 *\n\n[Event \"null\"]\n\n1. -- *\n",
    );
    assert!(matches!(
        list_book_starts(&book_setup("null2.pgn", 40), &null_second),
        Err(BookError::BrokenEntry {
            entry: 2,
            problem: BookEntryProblem::NonMoveStep,
            ..
        })
    ));
}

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
    let tag = super::edit_move_tree::format_time_control_tag(
        &TimeControl::Timed(vec![period, finish]),
        &TimeControl::Unlimited,
    );
    assert_eq!(tag, "40/60+1:30+0.500/-");
}

fn assert_setup_and_paused_errors(game: &mut PlayGame) {
    assert!(matches!(
        game.set_premove(uci("e2e4")),
        Err(PlayError::NotStarted)
    ));
    assert!(matches!(game.cancel_premove(), Err(PlayError::NotStarted)));
    assert!(matches!(
        game.take_back(Takeback::Last, Timestamp(0)),
        Err(PlayError::NotStarted)
    ));
}

fn assert_over_turn_errors(game: &mut PlayGame) {
    assert!(matches!(
        game.make_move(start_move("e2e4"), Timestamp(30)),
        Err(PlayError::GameOver)
    ));
    assert!(matches!(
        game.set_premove(uci("e2e4")),
        Err(PlayError::GameOver)
    ));
    assert!(matches!(game.cancel_premove(), Err(PlayError::GameOver)));
    assert!(matches!(
        game.offer_draw(Color::White, Timestamp(0)),
        Err(PlayError::GameOver)
    ));
}

fn assert_over_result_errors(game: &mut PlayGame) {
    assert!(matches!(
        game.accept_draw(Color::White, Timestamp(0)),
        Err(PlayError::GameOver)
    ));
    assert!(matches!(
        game.claim_draw(Color::White, Timestamp(0)),
        Err(PlayError::GameOver)
    ));
    assert!(matches!(
        game.resign(Color::White, Timestamp(0)),
        Err(PlayError::GameOver)
    ));
    assert!(matches!(game.abort(Timestamp(0)), Err(PlayError::GameOver)));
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

fn wrong_engine_reply(token: SearchToken, side: Color) -> BackgroundEvent {
    BackgroundEvent::Engine(EngineReply {
        side,
        token,
        result: Ok(search_end(None)),
    })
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
    use super::create_start;
    use super::resolve_setup::{ResolvedSetup, StartContent};
    use super::run_game::GameCore;
    let resolved = ResolvedSetup {
        white: human_side("White", TimeControl::Timed(Vec::new())),
        black: human_side("Black", timed(60_000, 0)),
        date: "2026.12.30".into(),
        start: StartChoice::Standard,
        book: None,
        colours: ColourChoice::FirstWhite,
        first_was_white: true,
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

struct PanicBooks;

impl OpeningBookFiles for PanicBooks {
    fn read_text(&self, _path: &std::path::Path) -> Result<String, BookError> {
        panic!("book read exploded");
    }

    fn polyglot_len(&self, _path: &std::path::Path) -> Result<u64, BookError> {
        Ok(0)
    }

    fn read_polyglot_chunk(
        &self,
        _path: &std::path::Path,
        _offset: u64,
        _length: usize,
    ) -> Result<Vec<u8>, BookError> {
        Ok(Vec::new())
    }
}

#[tokio::test]
async fn prepare_start_reports_missing_book_and_panicking_reader() {
    use super::create_game::prepare_start;
    use super::resolve_setup::ResolvedSetup;
    let runtime = tokio::runtime::Handle::current();
    let resolved = ResolvedSetup {
        white: human_side("White", timed(60_000, 0)),
        black: human_side("Black", timed(60_000, 0)),
        date: "2026.12.30".into(),
        start: StartChoice::OpeningBook,
        book: None,
        colours: ColourChoice::FirstWhite,
        first_was_white: true,
    };
    let mut random = RandomSource::seeded(1);
    let cancel = Cancel::new();
    let error = prepare_start(super::create_game::PrepareStart {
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
    let error = prepare_start(super::create_game::PrepareStart {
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

struct GatedBooks {
    gate: Arc<std::sync::Barrier>,
    bytes: Vec<u8>,
}

impl OpeningBookFiles for GatedBooks {
    fn read_text(&self, _path: &std::path::Path) -> Result<String, BookError> {
        Err(BookError::Empty(PathBuf::new()))
    }

    fn polyglot_len(&self, _path: &std::path::Path) -> Result<u64, BookError> {
        self.gate.wait();
        Ok(self.bytes.len() as u64)
    }

    fn read_polyglot_chunk(
        &self,
        _path: &std::path::Path,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, BookError> {
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        Ok(self.bytes[start..start + length].to_vec())
    }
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
    use super::build_search::active_period;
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

#[test]
fn pgn_with_only_a_byte_order_mark_is_an_empty_book() {
    let books = FakeBooks::with_text("bom.pgn", "\u{feff}");
    assert!(matches!(
        list_book_starts(&book_setup("bom.pgn", 40), &books),
        Err(BookError::Empty(_))
    ));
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

#[test]
fn clock_text_formats_units_low_time_and_next_visible_change() {
    use super::describe_clock::{clock_face, format_clock, next_clock_change};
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
    use super::describe_clock::{format_seconds, parse_seconds};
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
        "", " ", "abc", "1.", ".5", "1.2345", "1,5", "-1", "1.2.3", "1 2",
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
    assert_eq!(super::validate_form::parse_count(" 12 "), Ok(12));
    assert_eq!(
        super::validate_form::parse_count(""),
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

struct SlowLauncher {
    active: Arc<AtomicUsize>,
}

impl EngineLauncher for SlowLauncher {
    fn launch(
        &self,
        _engine: EngineBinary,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
        let active = Arc::clone(&self.active);
        Box::pin(async move {
            active.fetch_add(1, Ordering::SeqCst);
            let _guard = ActiveProcess(Arc::clone(&active));
            let _ = cancel;
            std::future::pending::<Result<Box<dyn EngineSession>, EngineError>>().await
        })
    }
}

struct ActiveProcess(Arc<AtomicUsize>);

impl Drop for ActiveProcess {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn engine_choices() -> Vec<EngineChoice> {
    vec![EngineChoice {
        name: "Stockfish".into(),
        binary: EngineBinary::new("/opt/stockfish"),
    }]
}

async fn wait_active(active: &AtomicUsize, count: usize) {
    let wait = async {
        loop {
            if active.load(Ordering::SeqCst) == count {
                return;
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), wait)
        .await
        .expect("launcher did not reach expected process count");
}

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

fn before_game(snapshot: &PlaySnapshot) -> &GameSnapshot {
    let PlayScreen::Game(game) = &snapshot.screen else {
        panic!("game expected");
    };
    game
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
async fn start_failures_return_to_the_form_at_the_right_field() {
    let mut tab = PlayTab::new(PlaySettings::default(), Vec::new());
    tab.apply(
        &PlayAction::EditSetup(SetupEdit::UseEngine {
            side: SideSlot::First,
            binary: Some(EngineBinary::new("/gone")),
        }),
        Timestamp(0),
        "2026.12.30",
    )
    .unwrap();
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    assert!(effects.start.is_none());
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    let failure = view.failure.expect("start failure");
    assert_eq!(failure.field, SetupField::FirstPlayer);
    assert_eq!(
        failure.reason,
        StartFailureReason::Setup(SetupProblem::EngineNotInstalled)
    );

    let mut tab = PlayTab::new(PlaySettings::default(), engine_choices());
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
    let error = PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
        .await
        .err()
        .unwrap();
    let finished = tab.finish_start(start.session, Err(error), Timestamp(0));
    assert!(!finished.accepted);
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    let failure = view.failure.expect("engine start failure");
    assert_eq!(failure.field, SetupField::SecondPlayer);
    assert!(matches!(
        failure.reason,
        StartFailureReason::Engine {
            side: Color::Black,
            ..
        }
    ));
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

struct CancelOnConfigureLauncher {
    closed: Arc<AtomicUsize>,
}

struct CancelOnConfigureSession {
    cancel: Cancel,
    closed: Arc<AtomicUsize>,
    description: crate::run_engine::EngineDescription,
    log: crate::run_engine::EngineLog,
}

impl EngineLauncher for CancelOnConfigureLauncher {
    fn launch(
        &self,
        _engine: EngineBinary,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
        let closed = Arc::clone(&self.closed);
        Box::pin(async move {
            Ok(Box::new(CancelOnConfigureSession {
                cancel,
                closed,
                description: crate::run_engine::EngineDescription {
                    name: "Cancel".into(),
                    author: "Test".into(),
                    options: Vec::new(),
                },
                log: crate::run_engine::EngineLog::new(16),
            }) as Box<dyn EngineSession>)
        })
    }
}

impl EngineSession for CancelOnConfigureSession {
    fn description(&self) -> &crate::run_engine::EngineDescription {
        &self.description
    }

    fn configure<'a>(
        &'a mut self,
        _options: &'a [OptionValue],
    ) -> BoxFuture<'a, Result<(), EngineError>> {
        let cancel = self.cancel.clone();
        Box::pin(async move {
            cancel.cancel();
            Ok(())
        })
    }

    fn search<'a>(
        &'a mut self,
        _request: SearchRequest,
        _cancel: Cancel,
        _on_line: crate::run_engine::LineSink,
    ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
        Box::pin(async { Err(EngineError::InvalidRequest) })
    }

    fn log(&self) -> crate::run_engine::EngineLog {
        self.log.clone()
    }

    fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
        let closed = Arc::clone(&self.closed);
        Box::pin(async move {
            closed.fetch_add(1, Ordering::SeqCst);
        })
    }
}

#[test]
fn minute_clock_parsing_formatting_presets_and_swaps_cover_units() {
    use super::describe_clock::{format_minutes, parse_minutes};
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
fn start_failure_maps_every_colour_choice_and_error_kind_to_its_field() {
    use super::locate_failure_field::start_failure;
    let mut form = SetupForm::default();
    let setup_error = SetupError {
        field: SetupField::FirstClock,
        problem: SetupProblem::NotANumber,
    };
    assert_eq!(
        start_failure(PlayError::Setup(setup_error), &form),
        Some(StartFailure {
            field: SetupField::FirstClock,
            reason: StartFailureReason::Setup(SetupProblem::NotANumber),
        })
    );
    assert_eq!(
        start_failure(
            PlayError::Book(BookError::NotFound(PathBuf::from("book.bin"))),
            &form
        ),
        Some(StartFailure {
            field: SetupField::OpeningBook,
            reason: StartFailureReason::Book(BookFault::Missing(PathBuf::from("book.bin"))),
        })
    );
    assert_eq!(start_failure(PlayError::GameOver, &form), None);
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::Silent,
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::FirstPlayer
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::Black,
                source: EngineError::Silent,
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::SecondPlayer
    );
    form.apply(SetupEdit::SetColours(ColourChoice::FirstBlack));
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::Silent,
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::SecondPlayer
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::Black,
                source: EngineError::Silent,
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::FirstPlayer
    );
    form.apply(SetupEdit::SetColours(ColourChoice::Random));
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/a")),
    });
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::Second,
        binary: Some(EngineBinary::new("/b")),
    });
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::NotFound(PathBuf::from("/a")),
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::FirstPlayer
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::NotExecutable(PathBuf::from("/b")),
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::SecondPlayer
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::NotFound(PathBuf::from("/c")),
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::FirstPlayer
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::Silent,
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::FirstPlayer
    );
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
        PlayGame::prepare_with_cancel(setup.clone(), deps, &cancel).await,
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
        PlayGame::prepare_with_cancel(setup, deps, &cancel).await,
        Err(PlayError::StartCancelled)
    ));
    assert_eq!(closed.load(Ordering::SeqCst), 1);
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
        token: super::describe_game::SearchToken::new(1),
        result: Err(EngineError::Silent),
    });
    tab.apply_background(PlaySessionId::new(0), dummy_event, Timestamp(0))
        .unwrap();
    tab.apply_background(
        PlaySessionId::new(99),
        BackgroundEvent::Engine(EngineReply {
            side: Color::White,
            token: super::describe_game::SearchToken::new(1),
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
                token: super::describe_game::SearchToken::new(1),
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
            token: super::describe_game::SearchToken::new(999),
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
        name: "Lossy",
        position: setup,
    };
    form.apply(SetupEdit::UseOpening(lossy));
    assert!(matches!(form.start, StartForm::Fen(_)));
}
