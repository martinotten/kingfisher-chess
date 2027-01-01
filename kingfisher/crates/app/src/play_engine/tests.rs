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

use super::choose_book_move::{polyglot_book_moves, select_weighted};
use super::choose_random::RandomSource;
use super::compute_book_hash::polyglot_hash;
use super::create_start;
use super::describe_game::BookFault;
use super::describe_setup::{
    BookSetup, ColourChoice, EnginePlayer, GameSetup, SidePlayer, SideSetup, StartChoice, Strength,
};
use super::error::{BookEntryProblem, BookError, SetupProblem};
use super::list_book_starts::list_book_starts;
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
        let (game, events) =
            crate::play_engine::PlayGame::start(setup, deps, now, &Cancel::new()).await?;
        Ok(Self { game, events })
    }

    async fn prepare(setup: GameSetup, deps: PlayDeps) -> Result<Self, PlayError> {
        let (game, events) =
            crate::play_engine::PlayGame::prepare(setup, deps, &Cancel::new()).await?;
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
        turns_board: false,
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

fn stored_with<T: serde::Serialize>(key: &str, value: &T) -> MemoryStore {
    let store = MemoryStore::new();
    store
        .write(key, &serde_json::to_string(value).unwrap())
        .unwrap();
    store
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

fn wrong_engine_reply(token: SearchToken, side: Color) -> BackgroundEvent {
    BackgroundEvent::Engine(EngineReply {
        side,
        token,
        result: Ok(search_end(None)),
    })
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

fn before_game(snapshot: &PlaySnapshot) -> &GameSnapshot {
    let PlayScreen::Game(game) = &snapshot.screen else {
        panic!("game expected");
    };
    game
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

mod check_engine_lifecycle;
mod check_form_and_snapshots;
mod check_game_rules;
mod format_clock;
mod play_against_engine;
mod play_book;
mod play_tab;
mod read_book_files;
mod remember_settings;
mod start_failures;
mod validate_setup;

impl PlayGame {
    pub(crate) fn active_search_token(&self) -> Option<SearchToken> {
        self.core.active_token
    }
}
