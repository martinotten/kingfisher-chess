//! Tests of the puzzle solving state machine, requests and session writer.

#![allow(
    clippy::cognitive_complexity,
    clippy::field_reassign_with_default,
    clippy::too_many_lines,
    reason = "behaviour tests follow complete multi-step flows"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kingfisher_domain::solve_puzzles::PuzzleLine;
use shakmaty::Position;

use crate::remember_choice::{ChoiceStore, MemoryStore, StoreError};
use crate::run_jobs::Cancel;

use super::*;

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

struct FakeState {
    puzzles: Mutex<Vec<(Puzzle, Vec<String>)>>,
    queries: Mutex<Vec<(PuzzleFilter, u64, u64)>>,
    opens: AtomicUsize,
    alive: AtomicUsize,
    next_error: Mutex<Option<SolvePuzzlesError>>,
    open_error: Mutex<Option<SolvePuzzlesError>>,
    delete_error: Mutex<Option<SolvePuzzlesError>>,
    deleted: Mutex<Vec<PathBuf>>,
}

struct FakeDatabase {
    state: Arc<FakeState>,
}

struct FakeHandle {
    state: Arc<FakeState>,
}

impl Drop for FakeHandle {
    fn drop(&mut self) {
        self.state.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl FakeDatabase {
    fn new(items: Vec<(Puzzle, Vec<String>)>) -> Arc<Self> {
        Arc::new(Self {
            state: Arc::new(FakeState {
                puzzles: Mutex::new(items),
                queries: Mutex::new(Vec::new()),
                opens: AtomicUsize::new(0),
                alive: AtomicUsize::new(0),
                next_error: Mutex::new(None),
                open_error: Mutex::new(None),
                delete_error: Mutex::new(None),
                deleted: Mutex::new(Vec::new()),
            }),
        })
    }

    fn set_next_error(&self, error: Option<SolvePuzzlesError>) {
        *self.state.next_error.lock().unwrap() = error;
    }

    fn set_open_error(&self, error: Option<SolvePuzzlesError>) {
        *self.state.open_error.lock().unwrap() = error;
    }

    fn set_delete_error(&self, error: Option<SolvePuzzlesError>) {
        *self.state.delete_error.lock().unwrap() = error;
    }

    fn queries(&self) -> Vec<(PuzzleFilter, u64, u64)> {
        self.state.queries.lock().unwrap().clone()
    }

    fn opens(&self) -> usize {
        self.state.opens.load(Ordering::SeqCst)
    }

    fn alive(&self) -> usize {
        self.state.alive.load(Ordering::SeqCst)
    }

    fn delete_calls(&self) -> usize {
        self.state.deleted.lock().unwrap().len()
    }
}

impl PuzzleDatabasePort for FakeDatabase {
    fn open(
        &self,
        _database: &Path,
        cancel: &Cancel,
    ) -> Result<OpenedPuzzleDatabase, SolvePuzzlesError> {
        self.state.opens.fetch_add(1, Ordering::SeqCst);
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        if let Some(error) = self.state.open_error.lock().unwrap().clone() {
            return Err(error);
        }
        self.state.alive.fetch_add(1, Ordering::SeqCst);
        let info = self.info();
        Ok(OpenedPuzzleDatabase {
            info,
            handle: Arc::new(FakeHandle {
                state: Arc::clone(&self.state),
            }),
        })
    }

    fn delete_database(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        if let Some(error) = self.state.delete_error.lock().unwrap().clone() {
            return Err(error);
        }
        self.state
            .deleted
            .lock()
            .unwrap()
            .push(database.to_path_buf());
        self.state.puzzles.lock().unwrap().clear();
        Ok(())
    }
}

impl FakeDatabase {
    fn info(&self) -> PuzzleDatabaseInfo {
        let puzzles = self.state.puzzles.lock().unwrap();
        let count = puzzles.len() as u64;
        let min = puzzles.iter().map(|item| item.0.rating).min();
        let max = puzzles.iter().map(|item| item.0.rating).max();
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        for (_, themes) in puzzles.iter() {
            for theme in themes {
                *counts.entry(theme.clone()).or_insert(0) += 1;
            }
        }
        PuzzleDatabaseInfo {
            puzzle_count: count,
            rating_range: min.zip(max).map(|(min, max)| RatingRange { min, max }),
            themes: counts
                .into_iter()
                .map(|(name, count)| ThemeCount { name, count })
                .collect(),
        }
    }
}

impl PuzzleDatabaseHandle for FakeHandle {
    fn next_puzzle(
        &self,
        query: NextPuzzleQuery<'_>,
        cancel: &Cancel,
    ) -> Result<NextPuzzleAnswer, SolvePuzzlesError> {
        if cancel.is_cancelled() {
            return Err(SolvePuzzlesError::Cancelled);
        }
        self.state
            .queries
            .lock()
            .unwrap()
            .push((query.filter.clone(), query.seed, query.cursor));
        if let Some(error) = self.state.next_error.lock().unwrap().clone() {
            return Err(error);
        }
        let puzzles = self.state.puzzles.lock().unwrap();
        let matching: Vec<&(Puzzle, Vec<String>)> = puzzles
            .iter()
            .filter(|(puzzle, themes)| {
                let rating = puzzle.rating.value();
                rating >= query.filter.range.min.value()
                    && rating <= query.filter.range.max.value()
                    && query
                        .filter
                        .themes
                        .iter()
                        .all(|wanted| themes.iter().any(|theme| theme == wanted))
            })
            .collect();
        let count = matching.len() as u64;
        if query.cursor >= count {
            return Ok(NextPuzzleAnswer::Exhausted { match_count: count });
        }
        let Some(item) = matching.get(query.cursor as usize) else {
            return Ok(NextPuzzleAnswer::Exhausted { match_count: count });
        };
        Ok(NextPuzzleAnswer::Puzzle(NextPuzzle {
            puzzle: item.0.clone(),
            next_cursor: query.cursor.saturating_add(1),
        }))
    }
}

#[derive(Default)]
struct FakeSessions {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    backups: Mutex<Vec<PathBuf>>,
    writes: AtomicUsize,
    fail_write: Mutex<bool>,
    fail_read: Mutex<bool>,
    fail_quarantine: Mutex<bool>,
}

impl FakeSessions {
    fn key(database: &Path) -> String {
        database.to_string_lossy().into_owned()
    }

    fn put(&self, database: &Path, bytes: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(Self::key(database), bytes.to_vec());
    }

    fn get(&self, database: &Path) -> Option<Vec<u8>> {
        self.files
            .lock()
            .unwrap()
            .get(&Self::key(database))
            .cloned()
    }

    fn write_count(&self) -> usize {
        self.writes.load(Ordering::SeqCst)
    }
}

impl PuzzleSessionPort for FakeSessions {
    fn read_session(&self, database: &Path) -> Result<Option<Vec<u8>>, SolvePuzzlesError> {
        if *self.fail_read.lock().unwrap() {
            return Err(SolvePuzzlesError::SessionStorage(database.to_path_buf()));
        }
        Ok(self.get(database))
    }

    fn quarantine_session(&self, database: &Path) -> Result<PathBuf, SolvePuzzlesError> {
        if *self.fail_quarantine.lock().unwrap() {
            return Err(SolvePuzzlesError::SessionStorage(database.to_path_buf()));
        }
        self.files.lock().unwrap().remove(&Self::key(database));
        let backup = PathBuf::from(format!("/profile/{}.unreadable", database.display()));
        self.backups.lock().unwrap().push(backup.clone());
        Ok(backup)
    }

    fn write_session(&self, database: &Path, bytes: &[u8]) -> Result<(), SolvePuzzlesError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        if *self.fail_write.lock().unwrap() {
            return Err(SolvePuzzlesError::SessionStorage(database.to_path_buf()));
        }
        self.put(database, bytes);
        Ok(())
    }

    fn delete_session(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        self.files.lock().unwrap().remove(&Self::key(database));
        Ok(())
    }
}

fn puzzle(id: &str, fen: &str, moves: &str, rating: u16) -> Puzzle {
    Puzzle {
        id: PuzzleId::new(id),
        fen: fen.to_owned(),
        moves: moves.to_owned(),
        rating: Rating::new(rating),
        rating_deviation: 50,
        popularity: 80,
        nb_plays: 100,
        themes: Vec::new(),
    }
}

fn standard(id: &str, moves: &str, rating: u16) -> Puzzle {
    puzzle(id, START_FEN, moves, rating)
}

fn setup(
    items: Vec<(Puzzle, Vec<String>)>,
) -> (SolvePuzzles, Arc<FakeDatabase>, Arc<FakeSessions>) {
    let database = FakeDatabase::new(items);
    let sessions = Arc::new(FakeSessions::default());
    let flow = SolvePuzzles::new(database.clone(), sessions.clone());
    (flow, database, sessions)
}

fn open_flow(flow: &mut SolvePuzzles, path: &str, seed: u64) -> Result<(), SolvePuzzlesError> {
    let request = flow.request_open(Path::new(path), seed);
    let result = request.run(&Cancel::new());
    flow.apply_open_result(result)
}

fn fetch_next(flow: &mut SolvePuzzles, now: Duration) -> Result<Option<Puzzle>, SolvePuzzlesError> {
    let request = flow.request_next()?;
    let result = request.run(&Cancel::new());
    let applied = flow.apply_next_result(result, now)?;
    Ok(matches!(applied, NextPuzzleApplication::Started).then(|| flow.current().unwrap().clone()))
}

fn save_now(flow: &mut SolvePuzzles, sessions: &FakeSessions, now: Duration) {
    while let Some(request) = flow.take_session_write_request(now).unwrap() {
        let result = request.run();
        flow.take_session_write_result(result).unwrap();
        if *sessions.fail_write.lock().unwrap() {
            break;
        }
    }
}

fn corpus(count: u16, rating_base: u16) -> Vec<(Puzzle, Vec<String>)> {
    (0..count)
        .map(|index| {
            (
                standard(
                    &format!("p{index}"),
                    "e2e4 e7e5",
                    rating_base.saturating_add(index),
                ),
                Vec::new(),
            )
        })
        .collect()
}

#[test]
fn settings_round_trip_validate_and_use_the_choice_store() {
    let store = MemoryStore::new();
    let loaded = PuzzleSettings::load(&store);
    assert_eq!(loaded.settings, PuzzleSettings::default());
    assert!(!loaded.replaced);
    assert_eq!(loaded.settings.range.min.value(), 1000);
    assert_eq!(loaded.settings.range.max.value(), 1500);

    let custom = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1200),
            max: Rating::new(1700),
        },
        themes: vec!["mate".into(), "endgame".into()],
        progressive: true,
        hide_rating: true,
        auto_next: false,
        last_database: None,
    };
    custom.save(&store).unwrap();
    let loaded = PuzzleSettings::load(&store);
    assert_eq!(loaded.settings, custom);
    assert!(!loaded.replaced);
    assert_eq!(
        store.read(SETTINGS_KEY).as_deref(),
        Some(
            r#"{"range":{"min":1200,"max":1700},"themes":["mate","endgame"],"progressive":true,"hide_rating":true}"#
        )
    );
    store
        .write(
            SETTINGS_KEY,
            r#"{"range":{"min":2000,"max":1000},"themes":[],"progressive":false,"hide_rating":false}"#,
        )
        .unwrap();
    let reloaded = PuzzleSettings::load(&store);
    assert_eq!(reloaded.settings, PuzzleSettings::default());
    assert!(reloaded.replaced);
    let invalid = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1500),
            max: Rating::new(1400),
        },
        ..PuzzleSettings::default()
    };
    assert!(!invalid.is_valid());
    assert!(invalid.save(&store).is_err());

    let mut flow = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    let loaded = flow.load_settings(&store);
    assert!(loaded.replaced);
    assert_eq!(flow.settings(), &PuzzleSettings::default());
    flow.save_settings(&store).unwrap();
}

#[test]
fn opening_a_database_remembers_it_and_a_restart_restores_that_path() {
    let store = Arc::new(MemoryStore::new());
    let db = FakeDatabase::new(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db.clone(), sessions.clone()).with_store(store.clone());
    let effects = flow.apply(
        PuzzleAction::OpenDatabase(PathBuf::from("/tmp/last.duckdb")),
        Duration::ZERO,
    );
    drive_effects(&mut flow, effects, Duration::ZERO);
    assert_eq!(
        flow.settings().last_database.as_deref(),
        Some(Path::new("/tmp/last.duckdb"))
    );
    assert!(
        store
            .read(SETTINGS_KEY)
            .is_some_and(|text| text.contains("/tmp/last.duckdb"))
    );
    let mut reopened = SolvePuzzles::new(db, sessions).with_store(store.clone());
    let loaded = reopened.load_settings(store.as_ref());
    assert!(!loaded.replaced);
    assert_eq!(
        loaded.settings.last_database.as_deref(),
        Some(Path::new("/tmp/last.duckdb"))
    );
}

#[test]
fn open_request_runs_off_thread_and_releases_handle_on_close_or_stale() {
    let (mut flow, db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let request = flow.request_open(Path::new("/tmp/a.duckdb"), 7);
    assert_eq!(db.opens(), 0);
    assert_eq!(db.alive(), 0);
    flow.apply_open_result(request.run(&Cancel::new())).unwrap();
    assert_eq!(db.opens(), 1);
    assert_eq!(db.alive(), 1);
    assert_eq!(flow.database(), Some(Path::new("/tmp/a.duckdb")));

    let stale = flow.request_open(Path::new("/tmp/b.duckdb"), 8);
    let fresh = flow.request_open(Path::new("/tmp/c.duckdb"), 9);
    flow.apply_open_result(stale.run(&Cancel::new())).unwrap();
    assert_eq!(db.alive(), 1);
    assert_eq!(flow.database(), Some(Path::new("/tmp/a.duckdb")));
    flow.apply_open_result(fresh.run(&Cancel::new())).unwrap();
    assert_eq!(db.alive(), 1);
    assert_eq!(flow.database(), Some(Path::new("/tmp/c.duckdb")));
    flow.close_database();
    assert_eq!(db.alive(), 0);
    assert_eq!(flow.database(), None);
    let _ = sessions;

    let cancel = Cancel::new();
    cancel.cancel();
    let request = flow.request_open(Path::new("/tmp/d.duckdb"), 1);
    assert_eq!(
        flow.apply_open_result(request.run(&cancel)).err(),
        Some(SolvePuzzlesError::Cancelled)
    );
    assert_eq!(db.alive(), 0);
}

#[test]
fn open_errors_are_typed_and_keep_previous_state_until_applied() {
    let (mut flow, db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    open_flow(&mut flow, "/tmp/ok.duckdb", 1).unwrap();
    db.set_open_error(Some(SolvePuzzlesError::DatabaseNotFound(PathBuf::from(
        "/tmp/missing.duckdb",
    ))));
    let request = flow.request_open(Path::new("/tmp/missing.duckdb"), 2);
    assert!(flow.database().is_some());
    assert_eq!(
        flow.apply_open_result(request.run(&Cancel::new())),
        Err(SolvePuzzlesError::DatabaseNotFound(PathBuf::from(
            "/tmp/missing.duckdb"
        )))
    );
    assert_eq!(flow.database(), Some(Path::new("/tmp/ok.duckdb")));
    db.set_open_error(None);
    *sessions.fail_read.lock().unwrap() = true;
    let request = flow.request_open(Path::new("/tmp/read.duckdb"), 2);
    assert!(matches!(
        flow.apply_open_result(request.run(&Cancel::new())),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    *sessions.fail_read.lock().unwrap() = false;
}

#[test]
fn unreadable_and_newer_session_files_are_handled_on_open() {
    let (mut flow, _db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let path = Path::new("/tmp/broken.duckdb");
    sessions.put(path, b"not json");
    open_flow(&mut flow, "/tmp/broken.duckdb", 3).unwrap();
    assert!(matches!(
        flow.notice(),
        Some(SessionNotice::UnreadableFile { backup }) if backup.to_string_lossy().contains("unreadable")
    ));
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::NotStarted))
    );
    assert_eq!(sessions.backups.lock().unwrap().len(), 1);
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();

    let newer = br#"{"version": 9, "anything": true}"#;
    sessions.put(path, newer);
    flow.close_database();
    open_flow(&mut flow, "/tmp/broken.duckdb", 4).unwrap();
    assert_eq!(
        flow.notice(),
        Some(&SessionNotice::NewerFormat { version: 9 })
    );
    assert!(flow.take_flush_request().unwrap().is_none());
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("e7e5", Duration::from_millis(10)).unwrap();
    save_now(&mut flow, &sessions, Duration::from_secs(1));
    assert_eq!(sessions.get(path).unwrap(), newer);
    assert_eq!(sessions.write_count(), 0);
    flow.request_delete().unwrap().run(&Cancel::new());
    assert_eq!(sessions.get(path).unwrap(), newer);

    *sessions.fail_quarantine.lock().unwrap() = true;
    flow.close_database();
    sessions.put(path, b"broken again");
    let request = flow.request_open(path, 1);
    assert!(matches!(
        flow.apply_open_result(request.run(&Cancel::new())),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
}

#[test]
fn corrupt_session_contents_are_quarantined() {
    let (mut flow, _db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let path = Path::new("/tmp/corrupt.duckdb");
    let cases: Vec<Vec<u8>> = vec![
        b"[]".to_vec(),
        br#"{"version":1}"#.to_vec(),
        br#"{"version":0}"#.to_vec(),
        br#"{"version":1,"seed":1,"cursor":0,"filter":{"range":{"min":1000,"max":1500},"themes":[]},"results":{}}"#.to_vec(),
    ];
    for bytes in cases {
        sessions.put(path, &bytes);
        flow.close_database();
        open_flow(&mut flow, "/tmp/corrupt.duckdb", 1).unwrap();
        assert!(matches!(
            flow.notice(),
            Some(SessionNotice::UnreadableFile { .. })
        ));
    }
    let bad_moves = br#"{"version":1,"seed":1,"cursor":1,"filter":{"range":{"min":1000,"max":1500},"themes":[]},"results":{},"state":{"kind":"waiting","puzzle":{"id":"p1","fen":"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1","moves":"e2e4 e7e5","rating":1200,"rating_deviation":50,"popularity":80,"nb_plays":100},"played":["e2e4","z9z9"],"hint":"none","helped":false}}"#;
    sessions.put(path, bad_moves);
    flow.close_database();
    open_flow(&mut flow, "/tmp/corrupt.duckdb", 1).unwrap();
    assert!(matches!(
        flow.notice(),
        Some(SessionNotice::UnreadableFile { .. })
    ));
}

#[test]
fn moves_hints_and_replay_change_state_immediately_without_io() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec!["opening".into()]),
        (standard("p2", "d2d4 d7d5", 1300), vec!["endgame".into()]),
    ];
    let (mut flow, db, sessions) = setup(items);
    open_flow(&mut flow, "/tmp/puzzles.duckdb", 7).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(db.queries().len(), 1);
    assert_eq!(
        flow.session()
            .unwrap()
            .state()
            .attempt()
            .unwrap()
            .position()
            .turn(),
        shakmaty::Color::Black
    );
    assert_eq!(
        flow.submit_move("e7e4", Duration::ZERO),
        Err(SolvePuzzlesError::IllegalMove)
    );
    assert_eq!(sessions.write_count(), 0);
    assert_eq!(
        flow.submit_move("e7e6", Duration::from_millis(5)),
        Ok(MoveResult::Wrong)
    );
    assert_eq!(sessions.write_count(), 0);
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(
        flow.submit_move("e7e5", Duration::ZERO),
        Err(SolvePuzzlesError::NotWaiting)
    );
    assert_eq!(
        flow.hint(Duration::ZERO),
        Err(SolvePuzzlesError::NotWaiting)
    );
    assert_eq!(
        flow.session_save_deadline(),
        Some(Duration::from_millis(300))
    );

    flow.replay().unwrap();
    assert_eq!(
        flow.session_save_deadline(),
        Some(Duration::from_millis(300))
    );
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(
        flow.submit_move("e7e5", Duration::from_millis(10)),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(
        flow.reveal_solution(Duration::ZERO),
        Err(SolvePuzzlesError::NotWaiting)
    );

    let next = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(next.id, PuzzleId::new("p2"));
    assert_eq!(flow.hint(Duration::ZERO), Ok(HintStep::Piece));
    assert_eq!(flow.hint(Duration::ZERO), Ok(HintStep::Target));
    assert_eq!(flow.hint(Duration::from_millis(20)), Ok(HintStep::Solution));
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Failed)
    );
    let attempt = flow.session().unwrap().state().attempt().unwrap();
    assert_eq!(attempt.played().len(), 2);
    assert_eq!(attempt.hint(), HintStep::Solution);
}

#[test]
fn hint_then_correct_move_is_solved_with_help_and_does_not_raise_progressive() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
        (standard("p3", "c2c4 c7c5", 1400), vec![]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/help.duckdb", 5).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.hint(Duration::ZERO).unwrap();
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::SolvedWithHelp)
    );
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(flow.settings().range.min.value(), 1000);
    assert_eq!(flow.settings().range.max.value(), 1500);
    assert_eq!(flow.session().unwrap().filter().range.max.value(), 1500);
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p2"));
    let _ = sessions;
}

#[test]
fn multi_move_lines_castling_promotion_black_and_en_passant_work() {
    let ep_fen = "rnbqkbnr/ppp1pppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
    let items = vec![
        (standard("line", "e2e4 e7e5 g1f3 b8c6", 1200), vec![]),
        (
            puzzle(
                "mate",
                "7k/5ppp/8/8/8/8/5PPP/R1Q3K1 b - - 0 1",
                "f7f6 a1a8",
                1300,
            ),
            vec![],
        ),
        (
            standard("castle", "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 e1h1 h7h6", 1200),
            vec![],
        ),
        (
            puzzle(
                "promo",
                "8/P6k/8/8/8/8/p6K/8 w - - 0 1",
                "a7a8q a2a1n",
                1200,
            ),
            vec![],
        ),
        (
            puzzle(
                "black",
                "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
                "e7e5 g1f3",
                1200,
            ),
            vec![],
        ),
        (puzzle("ep", ep_fen, "d4e3 g1f3", 1200), vec![]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let _ = sessions;
    open_flow(&mut flow, "/tmp/moves.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("e7e5", Duration::ZERO),
        Ok(MoveResult::Correct { finished: false })
    );
    let attempt = flow.session().unwrap().state().attempt().unwrap();
    assert_eq!(attempt.played().len(), 3);
    assert_eq!(attempt.played()[2].uci, "g1f3");
    assert_eq!(attempt.position().turn(), shakmaty::Color::Black);
    assert_eq!(
        flow.submit_move("b8c6", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("c1c8", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    // Castling with the long UCI spelling is the same move as e1g1.
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    for reply in ["e7e5", "b8c6", "a7a6"] {
        assert_eq!(
            flow.submit_move(reply, Duration::ZERO),
            Ok(MoveResult::Correct { finished: false })
        );
    }
    assert_eq!(
        flow.submit_move("h7h6", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    // Promotion and en passant lines parse and play from their FENs.
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("a2a1n", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("g1f3", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("g1f3", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
}

#[test]
fn progressive_alternating_over_two_hundred_puzzles_neither_repeats_nor_ends_early() {
    let mut items = corpus(200, 1200);
    for (index, (puzzle, _)) in items.iter_mut().enumerate() {
        puzzle.moves = if index % 2 == 0 {
            "e2e4 e7e5".to_owned()
        } else {
            "d2d4 d7d5".to_owned()
        };
    }
    let (mut flow, db, sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    settings.range = RatingRange {
        min: Rating::new(1000),
        max: Rating::new(1500),
    };
    flow.set_settings(settings, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/progressive.duckdb", 42).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let mut steps = 0_usize;
    while let Some(current) = fetch_next(&mut flow, Duration::ZERO).unwrap() {
        assert!(seen.insert(current.id.clone()), "repeated {:?}", current.id);
        steps += 1;
        assert!(steps <= 200, "too many puzzles");
        if current
            .id
            .as_str()
            .ends_with(|ch: char| ch.is_ascii_digit())
        {
            // Alternate right and wrong while progressive mode moves the range.
            let digit: u32 = current.id.as_str()[1..].parse().unwrap();
            let reply = if digit.is_multiple_of(2) {
                "e7e5"
            } else {
                "e7e6"
            };
            flow.submit_move(reply, Duration::ZERO).unwrap();
        }
        assert!(steps <= 200);
        if seen.len() == 200 {
            break;
        }
        assert!(
            flow.session().unwrap().filter().range.is_valid(),
            "range must stay valid"
        );
    }
    assert_eq!(steps, 200);
    assert!(fetch_next(&mut flow, Duration::ZERO).unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    let queries = db.queries();
    assert!(queries.len() > 200);
    let _ = sessions;
}

#[test]
fn progressive_table_raises_lowers_keeps_with_help_and_widens_empty_ranges() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1500), vec!["rare".into()]),
        (standard("p2", "d2d4 d7d5", 1500), vec!["rare".into()]),
        (standard("p3", "c2c4 c7c5", 1200), vec!["rare".into()]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    settings.range = RatingRange {
        min: Rating::new(1000),
        max: Rating::new(2000),
    };
    settings.themes = vec!["rare".into()];
    flow.set_settings(settings, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/table.duckdb", 1).unwrap();
    let first = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(first.rating.value(), 1500);
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    // Solved at 1500 -> 1550..1600 has no puzzle; widen step by step to 1500..1650.
    let second = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(second.rating.value(), 1500);
    assert_eq!(flow.settings().range.min.value(), 1500);
    assert_eq!(flow.settings().range.max.value(), 1650);
    flow.submit_move("d7d6", Duration::ZERO).unwrap();
    // Failed at 1500 -> 1400..1450 has no puzzle; widen until 1200 is included.
    let third = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(third.rating.value(), 1200);
    assert_eq!(flow.settings().range.min.value(), 1200);
    assert_eq!(flow.settings().range.max.value(), 1650);
    let _ = sessions;
}

#[test]
fn progressive_widens_at_the_top_and_bottom_and_ends_when_nothing_matches() {
    let items = vec![
        (standard("top", "e2e4 e7e5", 3990), vec![]),
        (standard("top2", "d2d4 d7d5", 3990), vec![]),
        (standard("low", "c2c4 c7c5", 20), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    settings.range = RatingRange {
        min: Rating::new(3900),
        max: Rating::new(4000),
    };
    flow.set_settings(settings, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/bounds.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    // Solved at 3990 -> 4000..4000; widen to 3950..4000 and find top2.
    let second = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(second.id, PuzzleId::new("top2"));

    let (mut low_flow, _db2, _sessions2) = setup(vec![
        (standard("a", "e2e4 e7e5", 20), vec![]),
        (standard("b", "d2d4 d7d5", 20), vec![]),
    ]);
    let mut low = PuzzleSettings::default();
    low.progressive = true;
    low.range = RatingRange {
        min: Rating::new(0),
        max: Rating::new(100),
    };
    low_flow.set_settings(low, Duration::ZERO).unwrap();
    open_flow(&mut low_flow, "/tmp/low.duckdb", 2).unwrap();
    let _ = fetch_next(&mut low_flow, Duration::ZERO).unwrap();
    low_flow.submit_move("e7e6", Duration::ZERO).unwrap();
    let next = fetch_next(&mut low_flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(next.id, PuzzleId::new("b"));

    let (mut none_flow, _db3, _sessions3) = setup(vec![(
        standard("x", "e2e4 e7e5", 1200),
        vec!["rare".into()],
    )]);
    let mut none = PuzzleSettings::default();
    none.progressive = true;
    none.range = RatingRange {
        min: Rating::new(1000),
        max: Rating::new(1500),
    };
    none.themes = vec!["missing".into()];
    none_flow.set_settings(none, Duration::ZERO).unwrap();
    open_flow(&mut none_flow, "/tmp/none.duckdb", 3).unwrap();
    assert!(
        fetch_next(&mut none_flow, Duration::ZERO)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        none_flow.state(),
        Some(&PuzzleState::Ended(EndReason::NoMatchingPuzzles))
    );
}

#[test]
fn filter_changes_skip_answered_puzzles_until_explicitly_started_over() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec!["mate".into()]),
        (standard("p2", "d2d4 d7d5", 1900), vec!["endgame".into()]),
    ];
    let (mut flow, db, sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.range = RatingRange {
        min: Rating::new(1000),
        max: Rating::new(2000),
    };
    flow.set_settings(settings.clone(), Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/filter.duckdb", 7).unwrap();
    let first = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(first.id, PuzzleId::new("p1"));
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    let second = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(second.id, PuzzleId::new("p2"));
    flow.submit_move("d7d6", Duration::ZERO).unwrap();

    // Both answered; changing the filter and back must not repeat either.
    let narrow = PuzzleFilter::new(RatingRange {
        min: Rating::new(1800),
        max: Rating::new(2000),
    });
    flow.apply_filter(narrow, Duration::from_millis(1)).unwrap();
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::FilterChanged))
    );
    assert!(fetch_next(&mut flow, Duration::ZERO).unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    flow.apply_filter(settings.filter(), Duration::from_millis(2))
        .unwrap();
    assert!(fetch_next(&mut flow, Duration::ZERO).unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Solved)
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Failed)
    );

    // Starting over explicitly clears results and allows the same puzzles again.
    flow.start_over(99, Duration::from_millis(3)).unwrap();
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::NotStarted))
    );
    assert!(flow.outcome_for(&PuzzleId::new("p1")).is_none());
    let again = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(again.id, PuzzleId::new("p1"));
    assert_eq!(flow.session().unwrap().seed(), 99);
    assert!(flow.session_save_deadline().is_some());
    let queries = db.queries();
    assert!(queries.last().unwrap().2 <= 1);
    let _ = sessions;
}

#[test]
fn settings_and_filter_validation_leave_state_unchanged() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec!["mate".into()])];
    let (mut flow, _db, _sessions) = setup(items);
    let filter = PuzzleFilter::new(RatingRange {
        min: Rating::new(1300),
        max: Rating::new(1400),
    })
    .with_themes(vec!["mate".into()]);
    flow.apply_filter(filter.clone(), Duration::ZERO).unwrap();
    assert_eq!(flow.settings().filter(), filter);
    assert_eq!(
        flow.request_next().err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings, Duration::ZERO).unwrap();
    assert!(flow.settings().progressive);
    let invalid = PuzzleSettings {
        themes: vec!["".into()],
        ..PuzzleSettings::default()
    };
    assert_eq!(
        flow.set_settings(invalid, Duration::ZERO),
        Err(SolvePuzzlesError::InvalidSettings)
    );
    assert_eq!(
        flow.apply_filter(
            PuzzleFilter {
                range: RatingRange {
                    min: Rating::new(2000),
                    max: Rating::new(1000),
                },
                themes: Vec::new(),
            },
            Duration::ZERO
        ),
        Err(SolvePuzzlesError::InvalidSettings)
    );
    open_flow(&mut flow, "/tmp/settings.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let changed = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1000),
            max: Rating::new(1500),
        },
        themes: vec!["mate".into()],
        progressive: true,
        hide_rating: true,
        auto_next: false,
        last_database: None,
    };
    flow.set_settings(changed.clone(), Duration::from_millis(1))
        .unwrap();
    assert_eq!(flow.settings(), &changed);
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::FilterChanged))
    );
    assert_eq!(
        flow.session().unwrap().outcome_for(&PuzzleId::new("p1")),
        None
    );
    let mut quiet = changed;
    quiet.hide_rating = false;
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.set_settings(quiet.clone(), Duration::ZERO).unwrap();
    assert_eq!(flow.settings(), &quiet);
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
}

#[test]
fn session_writes_are_debounced_compact_and_failures_do_not_reject_moves() {
    let items = vec![
        (standard("p1", "e2e4 e7e5 g1f3 b8c6", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    open_flow(&mut flow, "/tmp/write.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::from_millis(100)).unwrap();
    assert_eq!(
        flow.session_save_deadline(),
        Some(Duration::from_millis(100 + SESSION_DEBOUNCE_MS))
    );
    assert!(flow.is_session_pending());
    assert!(
        flow.take_session_write_request(Duration::from_millis(399))
            .unwrap()
            .is_none()
    );
    let request = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .unwrap();
    let result = request.run();
    assert!(flow.take_session_write_result(result).unwrap());
    assert!(!flow.is_session_pending());
    assert_eq!(sessions.write_count(), 1);
    let stored = sessions.get(Path::new("/tmp/write.duckdb")).unwrap();
    assert_eq!(
        stored.iter().filter(|byte| **byte == b'\n').count(),
        1,
        "session JSON is compact"
    );
    assert!(String::from_utf8_lossy(&stored).contains("\"version\":1"));

    // A mid-puzzle move marks dirty but does not schedule a write.
    flow.replay().unwrap();
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    assert!(flow.is_session_pending());
    assert_eq!(flow.session_save_deadline(), None);
    assert!(
        flow.take_session_write_request(Duration::from_secs(10))
            .unwrap()
            .is_none()
    );
    // Closing flushes the latest in-memory state, including the move.
    let flush = flow.take_flush_request().unwrap().unwrap();
    let result = flush.run();
    flow.take_session_write_result(result).unwrap();
    let flushed = String::from_utf8(sessions.get(Path::new("/tmp/write.duckdb")).unwrap()).unwrap();
    assert!(flushed.contains("e7e5"));
    flow.close_database();

    // A failed store keeps the state and reports once; the next change retries.
    open_flow(&mut flow, "/tmp/write.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::from_millis(1)).unwrap();
    flow.submit_move("e7e6", Duration::from_millis(2)).unwrap();
    *sessions.fail_write.lock().unwrap() = true;
    let failed = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .unwrap();
    let failed_result = failed.run();
    assert!(matches!(
        flow.take_session_write_result(failed_result),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    assert!(flow.is_session_pending());
    assert_eq!(flow.session_save_deadline(), None);
    // No new change: nothing is written.
    assert!(
        flow.take_session_write_request(Duration::from_secs(5))
            .unwrap()
            .is_none()
    );
    // The move was not rejected; a later change retries and reports success.
    let _ = fetch_next(&mut flow, Duration::from_millis(3)).unwrap();
    let retry = flow
        .take_session_write_request(Duration::from_millis(500))
        .unwrap()
        .unwrap();
    *sessions.fail_write.lock().unwrap() = false;
    let retry_result = retry.run();
    assert!(flow.take_session_write_result(retry_result).unwrap());
    assert!(!flow.is_session_pending());
}

#[test]
fn stale_session_write_results_are_ignored() {
    let (mut flow, _db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    open_flow(&mut flow, "/tmp/stale.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::from_millis(1)).unwrap();
    let first = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .unwrap();
    let second = flow.take_flush_request().unwrap().unwrap();
    let first_result = first.run();
    assert!(!flow.take_session_write_result(first_result).unwrap());
    let second_result = second.run();
    assert!(flow.take_session_write_result(second_result).unwrap());
    assert!(!flow.is_session_pending());
    let _ = sessions;
}

#[test]
fn session_round_trips_all_states_and_keeps_results_after_restart() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
        (standard("p3", "c2c4 c7c5", 1400), vec![]),
    ];
    let (mut flow, db, sessions) = setup(items);
    let path = "/tmp/round.duckdb";
    open_flow(&mut flow, path, 9).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("e7e6", Duration::ZERO).unwrap();
    save_now(&mut flow, &sessions, Duration::from_secs(1));
    flow.close_database();

    open_flow(&mut flow, path, 123).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(flow.session().unwrap().seed(), 9);
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("d7d5", Duration::ZERO).unwrap();
    save_now(&mut flow, &sessions, Duration::from_secs(2));
    flow.close_database();
    open_flow(&mut flow, path, 1).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Solved(_))));
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert!(fetch_next(&mut flow, Duration::ZERO).unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    save_now(&mut flow, &sessions, Duration::from_secs(3));
    flow.close_database();
    open_flow(&mut flow, path, 1).unwrap();
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Solved)
    );
    let _ = db;
}

#[test]
fn damaged_puzzle_and_job_errors_report_once_and_keep_state() {
    let items = vec![(puzzle("bad", START_FEN, "e2e4 e7e4", 1200), vec![])];
    let (mut flow, db, _sessions) = setup(items);
    open_flow(&mut flow, "/tmp/bad.duckdb", 1).unwrap();
    assert_eq!(fetch_next(&mut flow, Duration::ZERO), Ok(None));
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    assert_eq!(
        flow.notice(),
        Some(&SessionNotice::DamagedPuzzles { count: 1 })
    );
    assert_eq!(
        flow.take_notice(),
        Some(SessionNotice::DamagedPuzzles { count: 1 })
    );
    assert!(flow.notice().is_none());
    db.set_next_error(Some(SolvePuzzlesError::DatabaseFailed("boom".into())));
    assert_eq!(
        fetch_next(&mut flow, Duration::ZERO),
        Err(SolvePuzzlesError::DatabaseFailed("boom".into()))
    );
    db.set_next_error(None);
    // Cancelling a next job returns Cancelled and keeps the old state.
    let cancel = Cancel::new();
    cancel.cancel();
    let request = flow.request_next().unwrap();
    let result = request.run(&cancel);
    assert_eq!(
        flow.apply_next_result(result, Duration::ZERO),
        Err(SolvePuzzlesError::Cancelled)
    );
}

#[test]
fn next_requests_do_no_io_until_run_and_stale_results_are_dropped() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
    ];
    let (mut flow, db, _sessions) = setup(items);
    open_flow(&mut flow, "/tmp/stale-next.duckdb", 1).unwrap();
    let first = flow.request_next().unwrap();
    assert!(db.queries().is_empty());
    let second = flow.request_next().unwrap();
    let first_result = first.run(&Cancel::new());
    assert_eq!(
        flow.apply_next_result(first_result, Duration::ZERO)
            .unwrap(),
        NextPuzzleApplication::Stale
    );
    assert!(flow.current().is_none());
    let second_result = second.run(&Cancel::new());
    assert_eq!(
        flow.apply_next_result(second_result, Duration::ZERO)
            .unwrap(),
        NextPuzzleApplication::Started
    );
    assert!(flow.current().is_some());
    let old = flow.request_next().unwrap();
    flow.apply_filter(
        PuzzleFilter::new(RatingRange {
            min: Rating::new(1000),
            max: Rating::new(2000),
        }),
        Duration::ZERO,
    )
    .unwrap();
    let old_result = old.run(&Cancel::new());
    let applied = flow.apply_next_result(old_result, Duration::ZERO).unwrap();
    assert_eq!(applied, NextPuzzleApplication::StaleFilterChanged);
}

#[test]
fn delete_requests_drop_the_handle_and_report_errors() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, db, sessions) = setup(items);
    let path = Path::new("/tmp/delete.duckdb");
    assert_eq!(
        flow.request_delete().err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
    open_flow(&mut flow, "/tmp/delete.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    save_now(&mut flow, &sessions, Duration::from_secs(1));
    assert!(sessions.get(path).is_some());
    let request = flow.request_delete().unwrap();
    assert_eq!(db.alive(), 0);
    assert_eq!(flow.database(), None);
    let result = request.run(&Cancel::new());
    flow.apply_delete_result(result).unwrap();
    assert_eq!(db.delete_calls(), 1);
    assert!(sessions.get(path).is_none());
    let cancel = Cancel::new();
    cancel.cancel();
    let (mut flow2, db2, _) = setup(vec![(standard("p2", "e2e4 e7e5", 1200), vec![])]);
    open_flow(&mut flow2, "/tmp/delete2.duckdb", 1).unwrap();
    let req = flow2.request_delete().unwrap();
    let res = req.run(&cancel);
    assert_eq!(
        flow2.apply_delete_result(res),
        Err(SolvePuzzlesError::Cancelled)
    );
    assert_eq!(db2.delete_calls(), 0);
}

#[test]
fn two_sessions_on_one_database_keep_independent_state() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
    ];
    let db = FakeDatabase::new(items);
    let mut a = SolvePuzzles::new(db.clone(), Arc::new(FakeSessions::default()));
    let mut b = SolvePuzzles::new(db.clone(), Arc::new(FakeSessions::default()));
    open_flow(&mut a, "/tmp/shared.duckdb", 1).unwrap();
    open_flow(&mut b, "/tmp/shared.duckdb", 2).unwrap();
    let _ = fetch_next(&mut a, Duration::ZERO).unwrap();
    let _ = fetch_next(&mut b, Duration::ZERO).unwrap();
    a.submit_move("e7e5", Duration::ZERO).unwrap();
    assert_eq!(
        a.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Solved)
    );
    assert_eq!(b.outcome_for(&PuzzleId::new("p1")), None);
    assert!(matches!(b.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(
        b.submit_move("e7e5", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(db.alive(), 2);
}

#[test]
fn encode_session_is_compact_and_handles_fifty_thousand_results() {
    let results: BTreeMap<PuzzleId, PuzzleOutcome> = (0..50_000_u32)
        .map(|index| {
            (
                PuzzleId::new(format!("p{index:05}")),
                match index % 3 {
                    0 => PuzzleOutcome::Solved,
                    1 => PuzzleOutcome::SolvedWithHelp,
                    _ => PuzzleOutcome::Failed,
                },
            )
        })
        .collect();
    let session = PuzzleSession::with_results(PuzzleFilter::default(), 11, results);
    let bytes = encode_session(&session).unwrap();
    assert!(bytes.len() < 2_500_000);
    assert_eq!(bytes.iter().filter(|byte| **byte == b'\n').count(), 1);
    assert!(!bytes.windows(2).any(|pair| pair == b": "));
    let parsed = store_session::parse_session(&bytes);
    match parsed {
        store_session::ParsedSession::Valid(restored) => {
            assert_eq!(restored.results().len(), 50_000);
            assert_eq!(restored.excluded().len(), 50_000);
        }
        _ => panic!("encoded session did not parse"),
    }
}

#[test]
fn error_messages_and_puzzle_id_text_are_readable() {
    let path = PathBuf::from("/tmp/x");
    let errors = [
        SolvePuzzlesError::NoDatabase,
        SolvePuzzlesError::InvalidSettings,
        SolvePuzzlesError::DatabaseNotFound(path.clone()),
        SolvePuzzlesError::NotADatabase(path.clone()),
        SolvePuzzlesError::LegacyDatabase(path.clone()),
        SolvePuzzlesError::NewerDatabase { version: 3 },
        SolvePuzzlesError::Locked(path.clone()),
        SolvePuzzlesError::ReadOnlyFolder(path.clone()),
        SolvePuzzlesError::DiskFull(path.clone()),
        SolvePuzzlesError::DatabaseFailed("detail".into()),
        SolvePuzzlesError::SessionStorage(path),
        SolvePuzzlesError::SessionFailed("encode".into()),
        SolvePuzzlesError::IllegalMove,
        SolvePuzzlesError::NotWaiting,
        SolvePuzzlesError::NoPuzzle,
        SolvePuzzlesError::InvalidPuzzle,
        SolvePuzzlesError::Cancelled,
    ];
    for error in errors {
        assert!(!error.to_string().is_empty());
    }
    let id = PuzzleId::new("abc");
    assert_eq!(id.as_str(), "abc");
    assert_eq!(id.to_string(), "abc");
    let line = PuzzleLine::parse(START_FEN, "e2e4 e7e5").unwrap();
    assert_eq!(line.len(), 2);
    assert_eq!(position_of(&line), shakmaty::Color::Black);
}

fn position_of(line: &PuzzleLine) -> shakmaty::Color {
    line.position_after(1).unwrap().turn()
}

#[test]
fn attempt_getters_ranges_and_reveal_paths_are_covered() {
    assert_eq!(
        RatingRange::new(Rating::new(1200), Rating::new(1200)),
        Some(RatingRange {
            min: Rating::new(1200),
            max: Rating::new(1200),
        })
    );
    assert_eq!(RatingRange::new(Rating::new(1300), Rating::new(1200)), None);
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5 g1f3", 1200), vec![]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let _ = sessions;
    open_flow(&mut flow, "/tmp/reveal.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    {
        let attempt = flow.session().unwrap().state().attempt().unwrap();
        assert_eq!(attempt.line().len(), 2);
        assert_eq!(attempt.hint(), HintStep::None);
    }
    flow.reveal_solution(Duration::from_millis(1)).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    // Revealing again on an already failed puzzle keeps the failed state.
    flow.reveal_solution(Duration::from_millis(2)).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    // Odd-length lines finish after the last automatic reply.
    let next = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(next.id, PuzzleId::new("p2"));
    assert_eq!(
        flow.submit_move("d7d5", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    // Starting over clears the two results and makes them available again.
    flow.start_over(2, Duration::ZERO).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("e7e5", Duration::ZERO).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.submit_move("d7d5", Duration::ZERO).unwrap();
    // Skip to end through start over on a single puzzle.
    let (mut ended, _db2, _sessions2) = setup(vec![(standard("solo", "e2e4 e7e5", 1200), vec![])]);
    open_flow(&mut ended, "/tmp/ended.duckdb", 1).unwrap();
    let _ = fetch_next(&mut ended, Duration::ZERO).unwrap();
    ended.submit_move("e7e5", Duration::ZERO).unwrap();
    assert!(fetch_next(&mut ended, Duration::ZERO).unwrap().is_none());
    assert_eq!(ended.replay().err(), Some(SolvePuzzlesError::NoPuzzle));
    assert_eq!(
        ended.hint(Duration::ZERO),
        Err(SolvePuzzlesError::NotWaiting)
    );
    assert_eq!(
        ended.reveal_solution(Duration::ZERO),
        Err(SolvePuzzlesError::NotWaiting)
    );
}

#[test]
fn result_application_and_writer_edge_paths_are_covered() {
    use super::request_next::NextPuzzleOutcome;

    let mut flow = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    let manual = NextPuzzleResult {
        job: flow.next_job,
        database_epoch: flow.database_epoch,
        filter_epoch: flow.filter_epoch,
        outcome: Ok(NextPuzzleOutcome::Ended {
            reason: EndReason::AllShown,
            cursor: 0,
            filter: PuzzleFilter::default(),
            skipped: 0,
        }),
    };
    assert_eq!(
        flow.apply_next_result(manual, Duration::ZERO),
        Err(SolvePuzzlesError::NoDatabase)
    );
    assert!(
        flow.take_session_write_request(Duration::ZERO)
            .unwrap()
            .is_none()
    );
    assert!(flow.take_flush_request().unwrap().is_none());
    assert!(!flow.is_session_pending());
    assert_eq!(flow.session_save_deadline(), None);

    let db = FakeDatabase::new(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db.clone(), sessions);
    open_flow(&mut flow, "/tmp/edges.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::from_millis(1)).unwrap();
    let request = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .unwrap();
    assert_eq!(flow.session_save_deadline(), None);
    assert_eq!(request.revision(), 1);
    let result = request.run();
    assert_eq!(result.revision(), 1);
    assert!(flow.take_session_write_result(result).unwrap());
    assert!(flow.take_flush_request().unwrap().is_none());
    // A delete error is returned when its result is current.
    db.set_delete_error(Some(SolvePuzzlesError::ReadOnlyFolder(PathBuf::from(
        "/tmp/edges.duckdb",
    ))));
    let delete = flow.request_delete().unwrap();
    let result = delete.run(&Cancel::new());
    assert_eq!(
        flow.apply_delete_result(result),
        Err(SolvePuzzlesError::ReadOnlyFolder(PathBuf::from(
            "/tmp/edges.duckdb"
        )))
    );

    // Stale delete results are ignored.
    let (mut stale_flow, db2, _) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    open_flow(&mut stale_flow, "/tmp/stale-delete.duckdb", 1).unwrap();
    let delete = stale_flow.request_delete().unwrap();
    let later = stale_flow.request_open(Path::new("/tmp/other.duckdb"), 2);
    let old_result = delete.run(&Cancel::new());
    assert_eq!(stale_flow.apply_delete_result(old_result), Ok(()));
    let open_result = later.run(&Cancel::new());
    stale_flow.apply_open_result(open_result).unwrap();
    let _ = db2.delete_calls();

    // Writer defaults and explicit debounce are usable directly.
    let writer = SessionWriter::default();
    assert!(!writer.is_pending());
    let mut custom = SessionWriter::with_debounce(Duration::from_millis(5));
    custom.changed(Some(Duration::from_millis(10)));
    assert_eq!(custom.deadline(), Some(Duration::from_millis(15)));
}

#[test]
fn corrupt_session_shapes_and_mismatched_lines_are_unreadable() {
    let mut results = BTreeMap::new();
    results.insert(PuzzleId::new("p1"), PuzzleOutcome::Solved);
    let base = serde_json::json!({
        "version": 1,
        "seed": 1,
        "cursor": 1,
        "filter": {"range": {"min": 1000, "max": 1500}, "themes": []},
        "results": {},
        "state": {
            "kind": "waiting",
            "puzzle": {
                "id": "p1",
                "fen": START_FEN,
                "moves": "e2e4 e7e5",
                "rating": 1200,
                "rating_deviation": 50,
                "popularity": 80,
                "nb_plays": 100
            },
            "played": ["e2e4", "e7e5"],
            "hint": "none",
            "helped": false
        }
    });
    let even_waiting = serde_json::to_vec(&base).unwrap();
    let mut mismatch = base;
    mismatch["state"]["played"] = serde_json::json!(["d2d4"]);
    let mismatch = serde_json::to_vec(&mismatch).unwrap();
    let bad_filter = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "seed": 1,
        "cursor": 0,
        "filter": {"range": {"min": 2000, "max": 1000}, "themes": []},
        "results": {},
        "state": {"kind": "ended", "reason": "not_started"}
    }))
    .unwrap();
    let missing_version = b"{\"seed\":1}";
    let (mut flow, _db, sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let path = "/tmp/corrupt-more.duckdb";
    for bytes in [even_waiting, mismatch, bad_filter, missing_version.to_vec()] {
        sessions.put(Path::new(path), &bytes);
        flow.close_database();
        open_flow(&mut flow, path, 1).unwrap();
        assert!(matches!(
            flow.notice(),
            Some(SessionNotice::UnreadableFile { .. })
        ));
    }
    let _ = results;
}

#[test]
fn solving_methods_report_no_database_without_changing_state() {
    let mut flow = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    assert_eq!(
        flow.submit_move("e2e4", Duration::ZERO).err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
    assert_eq!(
        flow.hint(Duration::ZERO).err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
    assert_eq!(
        flow.reveal_solution(Duration::ZERO).err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
    assert_eq!(flow.replay().err(), Some(SolvePuzzlesError::NoDatabase));
    assert_eq!(
        flow.start_over(7, Duration::ZERO).err(),
        Some(SolvePuzzlesError::NoDatabase)
    );
}

#[test]
fn damaged_puzzles_are_skipped_counted_and_reported_once() {
    let items = vec![
        (puzzle("bad-line", START_FEN, "e2e4 e7e4", 1200), vec![]),
        (puzzle("bad-fen", "not a fen", "e2e4 e7e5", 1200), vec![]),
        (standard("good", "e2e4 e7e5", 1200), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    open_flow(&mut flow, "/tmp/damaged.duckdb", 1).unwrap();
    let next = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(next.id, PuzzleId::new("good"));
    assert_eq!(
        flow.notice(),
        Some(&SessionNotice::DamagedPuzzles { count: 2 })
    );
    assert_eq!(
        flow.take_notice(),
        Some(SessionNotice::DamagedPuzzles { count: 2 })
    );
    assert!(flow.notice().is_none());
    assert!(fetch_next(&mut flow, Duration::ZERO).unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    assert!(flow.notice().is_none());
}

#[test]
fn progressive_widens_after_solved_with_help_and_unchanged_ranges() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1500), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    settings.range = RatingRange {
        min: Rating::new(1400),
        max: Rating::new(1600),
    };
    flow.set_settings(settings, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/help-widen.duckdb", 1).unwrap();
    let first = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(first.id, PuzzleId::new("p1"));
    flow.hint(Duration::ZERO).unwrap();
    flow.hint(Duration::ZERO).unwrap();
    assert_eq!(
        flow.submit_move("e7e5", Duration::ZERO),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::SolvedWithHelp)
    );
    let second = fetch_next(&mut flow, Duration::ZERO).unwrap().unwrap();
    assert_eq!(second.id, PuzzleId::new("p2"));
    assert!(flow.settings().range.min <= Rating::new(1200));

    let (mut unchanged, _db2, _sessions2) = setup(vec![
        (standard("low", "e2e4 e7e5", 0), vec![]),
        (standard("higher", "d2d4 d7d5", 100), vec![]),
    ]);
    let mut zero = PuzzleSettings::default();
    zero.progressive = true;
    zero.range = RatingRange {
        min: Rating::new(0),
        max: Rating::new(0),
    };
    unchanged.set_settings(zero, Duration::ZERO).unwrap();
    open_flow(&mut unchanged, "/tmp/unchanged-range.duckdb", 2).unwrap();
    let first = fetch_next(&mut unchanged, Duration::ZERO).unwrap().unwrap();
    assert_eq!(first.id, PuzzleId::new("low"));
    assert_eq!(
        unchanged.submit_move("e7e6", Duration::ZERO),
        Ok(MoveResult::Wrong)
    );
    let next = fetch_next(&mut unchanged, Duration::ZERO).unwrap().unwrap();
    assert_eq!(next.id, PuzzleId::new("higher"));
}

#[test]
fn open_result_applies_after_a_later_settings_change() {
    let (mut flow, _db, _sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let request = flow.request_open(Path::new("/tmp/open-race.duckdb"), 1);
    let result = request.run(&Cancel::new());
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings, Duration::ZERO).unwrap();
    flow.apply_open_result(result).unwrap();
    assert_eq!(flow.database(), Some(Path::new("/tmp/open-race.duckdb")));
}

#[test]
fn next_result_applies_after_replay_hint_and_other_state_changes() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    open_flow(&mut flow, "/tmp/next-race.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let request = flow.request_next().unwrap();
    let result = request.run(&Cancel::new());
    flow.replay().unwrap();
    flow.hint(Duration::ZERO).unwrap();
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings, Duration::ZERO).unwrap();
    flow.apply_next_result(result, Duration::ZERO).unwrap();
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p2"));
}

#[test]
fn newer_open_jobs_and_database_changes_stale_only_matching_jobs() {
    let (mut flow, _db, _sessions) = setup(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let first = flow.request_open(Path::new("/tmp/first.duckdb"), 1);
    let second = flow.request_open(Path::new("/tmp/second.duckdb"), 2);
    flow.apply_open_result(first.run(&Cancel::new())).unwrap();
    assert!(flow.database().is_none());
    flow.apply_open_result(second.run(&Cancel::new())).unwrap();
    assert_eq!(flow.database(), Some(Path::new("/tmp/second.duckdb")));

    let late = flow.request_open(Path::new("/tmp/late.duckdb"), 3);
    flow.close_database();
    flow.apply_open_result(late.run(&Cancel::new())).unwrap();
    assert!(flow.database().is_none());

    open_flow(&mut flow, "/tmp/current.duckdb", 4).unwrap();
    let pending = flow.request_next().unwrap();
    let result = pending.run(&Cancel::new());
    flow.close_database();
    assert_eq!(
        flow.apply_next_result(result, Duration::ZERO).unwrap(),
        NextPuzzleApplication::Stale
    );

    open_flow(&mut flow, "/tmp/current.duckdb", 4).unwrap();
    let pending = flow.request_next().unwrap();
    let result = pending.run(&Cancel::new());
    let next_open = flow.request_open(Path::new("/tmp/other.duckdb"), 5);
    flow.apply_open_result(next_open.run(&Cancel::new()))
        .unwrap();
    assert_eq!(
        flow.apply_next_result(result, Duration::ZERO).unwrap(),
        NextPuzzleApplication::Stale
    );
}

#[test]
fn closing_or_switching_databases_hands_out_the_last_pending_write() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let first_path = "/tmp/closed-write.duckdb";
    open_flow(&mut flow, first_path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    assert!(flow.is_session_pending());
    let request = flow
        .take_flush_request()
        .unwrap()
        .expect("write after close");
    let result = request.run();
    assert!(flow.take_session_write_result(result).unwrap());
    let bytes = sessions
        .get(Path::new(first_path))
        .expect("session written");
    match super::store_session::parse_session(&bytes) {
        super::store_session::ParsedSession::Valid(session) => {
            assert!(matches!(session.state(), PuzzleState::Waiting(_)));
        }
        _ => panic!("closed session write is not readable"),
    }
    assert!(!flow.is_session_pending());
    assert!(flow.take_flush_request().unwrap().is_none());

    let second_path = "/tmp/switch-write.duckdb";
    let third_path = "/tmp/other-write.duckdb";
    open_flow(&mut flow, second_path, 2).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let open = flow.request_open(Path::new(third_path), 3);
    flow.apply_open_result(open.run(&Cancel::new())).unwrap();
    assert_eq!(flow.database(), Some(Path::new(third_path)));
    let request = flow
        .take_flush_request()
        .unwrap()
        .expect("write after switch");
    request.run();
    let bytes = sessions
        .get(Path::new(second_path))
        .expect("old session written");
    match super::store_session::parse_session(&bytes) {
        super::store_session::ParsedSession::Valid(session) => {
            assert!(matches!(session.state(), PuzzleState::Waiting(_)));
        }
        _ => panic!("switched session write is not readable"),
    }
}

#[test]
fn an_older_flush_cannot_overwrite_a_newer_flush() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let path = "/tmp/write-order.duckdb";
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let older = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .expect("debounced write");
    flow.submit_move("e7e6", Duration::from_millis(1_000))
        .unwrap();
    let newer = flow.take_flush_request().unwrap().expect("flush write");
    let newer_result = newer.run();
    flow.take_session_write_result(newer_result).unwrap();
    let older_result = older.run();
    flow.take_session_write_result(older_result).unwrap();
    let bytes = sessions.get(Path::new(path)).expect("session written");
    match super::store_session::parse_session(&bytes) {
        super::store_session::ParsedSession::Valid(session) => {
            assert!(matches!(session.state(), PuzzleState::Failed(_)));
        }
        _ => panic!("ordered session write is not readable"),
    }
    assert_eq!(sessions.write_count(), 1);
}

#[test]
fn an_in_flight_write_cannot_recreate_a_deleted_session() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let path = "/tmp/deleted-session.duckdb";
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let outstanding = flow
        .take_session_write_request(Duration::from_millis(400))
        .unwrap()
        .expect("debounced write");
    let delete = flow.request_delete().unwrap();
    let delete_result = delete.run(&Cancel::new());
    flow.apply_delete_result(delete_result).unwrap();
    assert!(sessions.get(Path::new(path)).is_none());
    let write_result = outstanding.run();
    flow.take_session_write_result(write_result).unwrap();
    assert!(sessions.get(Path::new(path)).is_none());
}

#[test]
fn stale_delete_results_and_closed_sessions_for_deleted_database_are_removed() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    let path = "/tmp/delete-stale-closed.duckdb";
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    assert!(flow.is_session_pending());
    open_flow(&mut flow, path, 2).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    let first_delete = flow.request_delete().unwrap();
    open_flow(&mut flow, path, 3).unwrap();
    let second_delete = flow.request_delete().unwrap();
    let old_result = first_delete.run(&Cancel::new());
    assert_eq!(flow.apply_delete_result(old_result), Ok(()));
    assert_eq!(second_delete.run(&Cancel::new()).job, flow.delete_job);
    flow.close_database();

    let store = MemoryStore::default();
    let settings = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1100),
            max: Rating::new(1600),
        },
        themes: vec!["mate".into()],
        ..PuzzleSettings::default()
    };
    settings.save(&store).unwrap();
    let epoch = flow.filter_epoch;
    let loaded = flow.load_settings(&store);
    assert_eq!(loaded.settings, settings);
    assert_eq!(flow.filter_epoch, epoch.wrapping_add(1));
}

#[test]
fn failed_closed_write_keeps_bytes_pending_and_retries_until_success() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let path = "/tmp/closed-retry.duckdb";
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    *sessions.fail_write.lock().unwrap() = true;
    let request = flow.take_flush_request().unwrap().expect("first write");
    assert!(flow.is_session_pending());
    assert!(flow.take_flush_request().unwrap().is_none());
    let result = request.run();
    assert!(flow.take_session_write_result(result).is_err());
    assert!(flow.is_session_pending());
    assert_eq!(flow.closed_sessions.len(), 1);
    // The next debounced chance before the retry delay does not spin;
    // exactly at the 300 ms deadline it retries.
    assert!(
        flow.take_session_write_request(Duration::from_millis(299))
            .unwrap()
            .is_none()
    );
    *sessions.fail_write.lock().unwrap() = false;
    let retry = flow
        .take_session_write_request(Duration::from_millis(300))
        .unwrap()
        .expect("retry at backoff deadline");
    let result = retry.run();
    assert!(flow.take_session_write_result(result).unwrap());
    assert!(!flow.is_session_pending());
    assert!(flow.closed_sessions.is_empty());
    assert!(flow.take_flush_request().unwrap().is_none());
}

fn progress_items() -> Vec<(Puzzle, Vec<String>)> {
    vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]
}

#[test]
fn reopening_the_same_database_continues_from_pending_progress_in_both_job_orders() {
    let path = "/tmp/reopen-same.duckdb";
    // Open job runs before the write job.
    let (mut flow, _db, _sessions) = setup(progress_items());
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    let open_request = flow.request_open(Path::new(path), 7);
    let write_request = flow.take_flush_request().unwrap().expect("pending write");
    let open_result = open_request.run(&Cancel::new());
    let write_result = write_request.run();
    flow.apply_open_result(open_result).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p1"));
    assert!(flow.take_session_write_result(write_result).unwrap());

    // Write job runs before the open job.
    let (mut flow, _db, _sessions) = setup(progress_items());
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    let write_request = flow.take_flush_request().unwrap().expect("pending write");
    let open_request = flow.request_open(Path::new(path), 8);
    let write_result = write_request.run();
    let open_result = open_request.run(&Cancel::new());
    assert!(flow.take_session_write_result(write_result).unwrap());
    flow.apply_open_result(open_result).unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p1"));

    // The write fails, then the open job reads the old file; the pending state
    // still hands over the newest progress and stays pending for the next save.
    let (mut flow, _db, sessions) = setup(progress_items());
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    *sessions.fail_write.lock().unwrap() = true;
    let write_request = flow.take_flush_request().unwrap().expect("failed write");
    let open_request = flow.request_open(Path::new(path), 9);
    let write_result = write_request.run();
    let open_result = open_request.run(&Cancel::new());
    flow.apply_open_result(open_result).unwrap();
    assert!(flow.take_session_write_result(write_result).is_err());
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p1"));
    assert!(flow.is_session_pending());
    *sessions.fail_write.lock().unwrap() = false;
    let save = flow
        .take_flush_request()
        .unwrap()
        .expect("save restored progress");
    assert!(flow.take_session_write_result(save.run()).unwrap());
    assert!(!flow.is_session_pending());
    let _ = sessions;
}

#[test]
fn deleting_the_old_database_does_not_stale_an_in_flight_open() {
    let (mut flow, _db, _sessions) = setup(progress_items());
    open_flow(&mut flow, "/tmp/old-open.duckdb", 1).unwrap();
    let open_request = flow.request_open(Path::new("/tmp/new-open.duckdb"), 2);
    let delete_request = flow.request_delete().unwrap();
    let delete_result = delete_request.run(&Cancel::new());
    flow.apply_delete_result(delete_result).unwrap();
    flow.apply_open_result(open_request.run(&Cancel::new()))
        .unwrap();
    assert_eq!(flow.database(), Some(Path::new("/tmp/new-open.duckdb")));
}

#[test]
fn disk_newer_format_without_pending_state_is_reported() {
    let (mut flow, _db, sessions) = setup(progress_items());
    let path = "/tmp/newer-disk-only.duckdb";
    sessions.put(Path::new(path), br#"{"version": 12, "future": true}"#);
    open_flow(&mut flow, path, 4).unwrap();
    assert_eq!(
        flow.notice(),
        Some(&SessionNotice::NewerFormat { version: 12 })
    );
    assert!(flow.take_flush_request().unwrap().is_none());
}

#[test]
fn opening_another_database_keeps_other_closed_writes_and_delete_keeps_them() {
    let (mut flow, _db, _sessions) = setup(progress_items());
    open_flow(&mut flow, "/tmp/closed-a.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    assert_eq!(flow.closed_sessions.len(), 1);
    open_flow(&mut flow, "/tmp/open-b.duckdb", 2).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    open_flow(&mut flow, "/tmp/open-c.duckdb", 3).unwrap();
    assert_eq!(flow.closed_sessions.len(), 2);
    let delete = flow.request_delete().unwrap();
    delete.run(&Cancel::new());
    assert_eq!(flow.closed_sessions.len(), 2);
}

#[test]
fn hint_steps_schedule_saving_only_for_the_solution() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    open_flow(&mut flow, "/tmp/hint-save.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    save_now(&mut flow, &sessions, Duration::from_millis(400));
    assert_eq!(flow.session_save_deadline(), None);
    assert_eq!(flow.hint(Duration::from_millis(500)), Ok(HintStep::Piece));
    assert_eq!(flow.session_save_deadline(), None);
    assert_eq!(flow.hint(Duration::from_millis(600)), Ok(HintStep::Target));
    assert_eq!(flow.session_save_deadline(), None);
    assert_eq!(
        flow.hint(Duration::from_millis(700)),
        Ok(HintStep::Solution)
    );
    assert_eq!(
        flow.session_save_deadline(),
        Some(Duration::from_millis(1000))
    );
}

#[test]
fn a_clean_next_result_does_not_report_damaged_puzzles() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    open_flow(&mut flow, "/tmp/clean-next.duckdb", 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    assert!(flow.notice().is_none());
}

#[test]
fn save_settings_round_trips_through_the_store() {
    let mut flow = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    settings.themes = vec!["mate".into()];
    flow.set_settings(settings.clone(), Duration::ZERO).unwrap();
    let store = MemoryStore::default();
    flow.save_settings(&store).unwrap();
    assert_eq!(PuzzleSettings::load(&store).settings, settings);
}

#[test]
fn reopening_with_an_in_flight_write_keeps_gate_order() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let path = "/tmp/reopen-gate.duckdb";
    open_flow(&mut flow, path, 1).unwrap();
    let _ = fetch_next(&mut flow, Duration::ZERO).unwrap();
    flow.close_database();
    let old_request = flow.take_flush_request().unwrap().expect("old write");
    let open = flow.request_open(Path::new(path), 2);
    flow.apply_open_result(open.run(&Cancel::new())).unwrap();
    assert_eq!(
        flow.submit_move("e7e6", Duration::from_millis(100)),
        Ok(MoveResult::Wrong)
    );
    let new_request = flow.take_flush_request().unwrap().expect("new write");
    let new_result = new_request.run();
    assert!(flow.take_session_write_result(new_result).unwrap());
    let old_result = old_request.run();
    assert!(flow.take_session_write_result(old_result).unwrap());
    let bytes = sessions.get(Path::new(path)).expect("written session");
    match super::store_session::parse_session(&bytes) {
        super::store_session::ParsedSession::Valid(session) => {
            assert!(matches!(session.state(), PuzzleState::Failed(_)));
        }
        _ => panic!("session must be readable"),
    }
}

fn drive_effects(
    flow: &mut SolvePuzzles,
    effects: Vec<PuzzleEffect>,
    now: Duration,
) -> Vec<PuzzleEffect> {
    let mut queue: std::collections::VecDeque<PuzzleEffect> = effects.into();
    let mut left = Vec::new();
    while let Some(effect) = queue.pop_front() {
        match effect {
            PuzzleEffect::Open(request) => {
                let result = request.run(&Cancel::new());
                queue.extend(flow.apply(PuzzleAction::OpenResult(Box::new(result)), now));
            }
            PuzzleEffect::Next(request) => {
                let result = request.run(&Cancel::new());
                queue.extend(flow.apply(PuzzleAction::NextResult(Box::new(result)), now));
            }
            PuzzleEffect::Delete(request) => {
                let result = request.run(&Cancel::new());
                queue.extend(flow.apply(PuzzleAction::DeleteResult(result), now));
            }
            PuzzleEffect::Write(request) => {
                let result = request.run();
                queue.extend(flow.apply(PuzzleAction::WriteResult(result), now));
            }
            PuzzleEffect::SaveSettings(request) => {
                let result = request.run();
                queue.extend(flow.apply(PuzzleAction::SettingsSaveResult(result), now));
            }
            PuzzleEffect::OpenGame { .. } => left.push(effect),
        }
    }
    left
}

fn start_tab(flow: &mut SolvePuzzles, path: &str, now: Duration) -> Vec<PuzzleEffect> {
    let effects = flow.apply(PuzzleAction::OpenDatabase(PathBuf::from(path)), now);
    drive_effects(flow, effects, now)
}

fn next_tab(flow: &mut SolvePuzzles, now: Duration) -> Vec<PuzzleEffect> {
    let effects = flow.apply(PuzzleAction::Next, now);
    drive_effects(flow, effects, now)
}

#[test]
fn acceptance_no_database_snapshot_is_ready_for_import_and_open() {
    let flow = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.phase, PuzzleTabPhase::NoDatabase);
    assert!(snapshot.database.is_none());
    assert!(snapshot.board.is_none());
    assert!(snapshot.error.is_none());
    assert_eq!(snapshot.progress, PuzzleProgress::default());
    assert!(snapshot.history.is_empty());
}

#[test]
fn acceptance_solve_animation_queue_wrong_takeback_and_underpromotion() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (
            puzzle(
                "promo",
                "8/P6k/8/8/8/8/p6K/8 w - - 0 1",
                "a7a8q a2a1n",
                1300,
            ),
            vec![],
        ),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let _ = sessions;
    start_tab(&mut flow, "/tmp/accept-solve.duckdb", Duration::ZERO);
    let snapshot = flow.snapshot();
    let board = snapshot.board.as_ref().expect("board after open");
    assert_eq!(snapshot.phase, PuzzleTabPhase::Solving);
    assert!(snapshot.opponent_moving);
    assert_eq!(board.turn, shakmaty::Color::Black);
    assert_eq!(board.solver, shakmaty::Color::Black);
    assert_eq!(
        board.last_move,
        Some((shakmaty::Square::E2, shakmaty::Square::E4))
    );
    assert_eq!(board.hint, HintStep::None);
    assert_eq!(
        board.solution.as_ref(),
        &["e2e4".to_owned(), "e7e5".to_owned()]
    );

    // Premature input during the opponent move is queued, never counted wrong.
    let effects = flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(50),
    );
    assert!(effects.is_empty());
    assert_eq!(flow.snapshot().queued_move.as_deref(), Some("e7e5"));
    assert_eq!(flow.snapshot().progress.wrong, 0);
    let effects = flow.apply(PuzzleAction::FinishOpponentMove, Duration::from_millis(250));
    assert!(effects.is_empty());
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.progress.solved, 1);
    assert_eq!(
        snapshot.board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Solved)
    );

    next_tab(&mut flow, Duration::from_millis(300));
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::from_millis(550));
    flow.apply(
        PuzzleAction::SubmitMove("a2a1q".into()),
        Duration::from_millis(600),
    );
    // The underpromotion is the listed move and works.
    let effects = flow.apply(PuzzleAction::Replay, Duration::from_millis(700));
    assert!(effects.is_empty());
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::from_millis(950));
    let effects = flow.apply(
        PuzzleAction::SubmitMove("a2a1n".into()),
        Duration::from_millis(1000),
    );
    assert!(effects.is_empty());
    assert_eq!(
        flow.snapshot().board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Failed)
    );

    // Take a fresh wrong move to check show, automatic take-back and single count.
    let (mut flow2, _db2, _sessions2) = setup(vec![(standard("wrong", "e2e4 e7e5", 1200), vec![])]);
    start_tab(&mut flow2, "/tmp/accept-wrong.duckdb", Duration::ZERO);
    flow2.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow2.apply(
        PuzzleAction::SubmitMove("e7e6".into()),
        Duration::from_millis(100),
    );
    let shown = flow2.snapshot();
    assert_eq!(
        shown.board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Failed)
    );
    assert!(shown.wrong_move_pending);
    assert_eq!(shown.progress.wrong, 1);
    assert_eq!(shown.history.len(), 1);
    assert!(shown.board.as_ref().unwrap().last_move.is_some());
    let effects = flow2.apply(PuzzleAction::Timer, Duration::from_millis(800));
    assert!(
        effects
            .iter()
            .all(|effect| matches!(effect, PuzzleEffect::Write(_)))
    );
    let taken_back = flow2.snapshot();
    assert!(!taken_back.wrong_move_pending);
    assert_eq!(taken_back.progress.wrong, 1);
    assert_eq!(taken_back.history.len(), 1);
    assert!(matches!(flow2.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(
        taken_back.board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Failed)
    );
}

#[test]
fn acceptance_hints_solution_replay_arrows_and_auto_next() {
    let items = vec![
        (standard("p1", "e2e4 e7e5 g1f3 b8c6", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/accept-hints.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(PuzzleAction::Hint, Duration::from_millis(10));
    let first = flow.snapshot();
    let board = first.board.as_ref().unwrap();
    assert_eq!(board.hint, HintStep::Piece);
    assert_eq!(board.hint_piece, Some(shakmaty::Square::E7));
    assert_eq!(board.hint_target, None);
    flow.apply(PuzzleAction::Hint, Duration::from_millis(20));
    let second = flow.snapshot();
    let board = second.board.as_ref().unwrap();
    assert_eq!(board.hint, HintStep::Target);
    assert_eq!(board.hint_piece, Some(shakmaty::Square::E7));
    assert_eq!(board.hint_target, Some(shakmaty::Square::E5));

    flow.apply(PuzzleAction::Hint, Duration::from_millis(30));
    let shown = flow.snapshot();
    assert_eq!(
        shown.board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(shown.progress.wrong, 1);
    assert_eq!(shown.board.as_ref().unwrap().solution.len(), 4);
    flow.apply(PuzzleAction::ReplayBack, Duration::from_millis(40));
    let back = flow.snapshot();
    assert_eq!(back.board.as_ref().unwrap().replaying, Some(3));
    assert_eq!(back.board.as_ref().unwrap().position.fullmoves().get(), 2);
    flow.apply(PuzzleAction::ReplayStart, Duration::from_millis(50));
    assert_eq!(flow.snapshot().board.as_ref().unwrap().replaying, Some(0));
    assert_eq!(
        flow.snapshot().board.as_ref().unwrap().position.turn(),
        shakmaty::Color::White
    );
    flow.apply(PuzzleAction::ReplayForward, Duration::from_millis(60));
    flow.apply(PuzzleAction::ReplayEnd, Duration::from_millis(70));
    assert_eq!(flow.snapshot().board.as_ref().unwrap().replaying, Some(4));
    assert!(flow.snapshot().board.as_ref().unwrap().last_move.is_some());

    next_tab(&mut flow, Duration::from_millis(80));
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::from_millis(300));
    flow.apply(PuzzleAction::RevealSolution, Duration::from_millis(310));
    assert_eq!(flow.snapshot().progress.wrong, 2);
    assert_eq!(
        flow.snapshot().board.as_ref().unwrap().outcome,
        Some(PuzzleOutcome::Failed)
    );

    // Solving with auto-next asks for the next puzzle immediately.
    let (mut auto_flow, _db2, _sessions2) = setup(vec![(standard("a", "e2e4 e7e5", 1200), vec![])]);
    let mut settings = PuzzleSettings::default();
    settings.auto_next = true;
    auto_flow.apply(PuzzleAction::SetSettings(settings), Duration::ZERO);
    start_tab(&mut auto_flow, "/tmp/accept-auto.duckdb", Duration::ZERO);
    auto_flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    let effects = auto_flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(10),
    );
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Next(_)))
    );
}

#[test]
fn acceptance_filter_change_keeps_board_and_no_match_names_filter() {
    let items = vec![
        (
            standard("both", "e2e4 e7e5", 1200)
                .tap(|p| p.themes = vec!["mate".into(), "fork".into()]),
            vec!["mate".into(), "fork".into()],
        ),
        (
            standard("other", "d2d4 d7d5", 1400).tap(|p| p.themes = vec!["mate".into()]),
            vec!["mate".into()],
        ),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/accept-filter.duckdb", Duration::ZERO);
    let before = flow.snapshot();
    let old_position = before.board.as_ref().unwrap().position.clone();
    let filter = PuzzleFilter::new(RatingRange {
        min: Rating::new(1100),
        max: Rating::new(1300),
    })
    .with_themes(vec!["mate".into(), "fork".into()]);
    let effects = flow.apply(
        PuzzleAction::SetFilter(filter.clone()),
        Duration::from_millis(100),
    );
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Next(_)))
    );
    let changing = flow.snapshot();
    assert!(changing.loading_next);
    assert_eq!(changing.phase, PuzzleTabPhase::Solving);
    assert!(changing.board.is_some());
    assert_eq!(changing.board.as_ref().unwrap().position, old_position);
    assert_eq!(changing.filter, filter);
    drive_effects(&mut flow, effects, Duration::from_millis(100));
    let after = flow.snapshot();
    assert!(!after.loading_next);
    assert_eq!(after.board.as_ref().unwrap().id, PuzzleId::new("both"));
    assert!(!after.board.as_ref().unwrap().themes.is_empty());

    let empty = PuzzleFilter::new(RatingRange {
        min: Rating::new(1100),
        max: Rating::new(1300),
    })
    .with_themes(vec!["missing".into()]);
    let effects = flow.apply(
        PuzzleAction::SetFilter(empty.clone()),
        Duration::from_millis(200),
    );
    drive_effects(&mut flow, effects, Duration::from_millis(200));
    let ended = flow.snapshot();
    assert_eq!(
        ended.phase,
        PuzzleTabPhase::Ended(EndReason::NoMatchingPuzzles)
    );
    assert_eq!(ended.filter, empty);
    assert!(ended.board.is_none());
    let invalid = PuzzleFilter::new(RatingRange {
        min: Rating::new(1500),
        max: Rating::new(1400),
    });
    let effects = flow.apply(PuzzleAction::SetFilter(invalid), Duration::from_millis(300));
    assert!(effects.is_empty());
    assert_eq!(
        flow.snapshot().error,
        Some(SolvePuzzlesError::InvalidSettings)
    );
}

trait Tap: Sized {
    fn tap(self, f: impl FnOnce(&mut Self)) -> Self;
}

impl<T> Tap for T {
    fn tap(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

#[test]
fn acceptance_rating_and_themes_stay_hidden_until_result_and_choice_is_stored() {
    let store = Arc::new(MemoryStore::new());
    let items = vec![(
        standard("p1", "e2e4 e7e5", 1200).tap(|p| p.themes = vec!["mate".into()]),
        vec!["mate".into()],
    )];
    let db = FakeDatabase::new(items);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db, sessions).with_store(store.clone());
    let mut settings = PuzzleSettings::default();
    settings.hide_rating = true;
    let effects = flow.apply(PuzzleAction::SetSettings(settings), Duration::ZERO);
    drive_effects(&mut flow, effects, Duration::ZERO);
    assert!(
        store
            .read(SETTINGS_KEY)
            .unwrap()
            .contains("\"hide_rating\":true")
    );
    start_tab(&mut flow, "/tmp/accept-hidden.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    let hidden = flow.snapshot();
    let board = hidden.board.as_ref().unwrap();
    assert_eq!(board.rating, None);
    assert!(board.themes.is_empty());
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(10),
    );
    let revealed = flow.snapshot();
    let board = revealed.board.as_ref().unwrap();
    assert_eq!(board.rating, Some(Rating::new(1200)));
    assert_eq!(board.themes, vec!["mate".to_owned()]);
}

#[test]
fn acceptance_session_numbers_history_and_reopen_do_not_count_twice() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
        (standard("p3", "c2c4 c7c5", 1200), vec![]),
    ];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/accept-history.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(2000),
    );
    next_tab(&mut flow, Duration::from_millis(2100));
    flow.apply(
        PuzzleAction::FinishOpponentMove,
        Duration::from_millis(2100),
    );
    flow.apply(
        PuzzleAction::SubmitMove("d7d6".into()),
        Duration::from_millis(5100),
    );
    next_tab(&mut flow, Duration::from_millis(5200));
    flow.apply(
        PuzzleAction::FinishOpponentMove,
        Duration::from_millis(5200),
    );
    flow.apply(
        PuzzleAction::SubmitMove("c7c5".into()),
        Duration::from_millis(6200),
    );
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.progress.solved, 2);
    assert_eq!(snapshot.progress.wrong, 1);
    assert_eq!(snapshot.progress.streak, 1);
    assert_eq!(snapshot.progress.total_time_ms, 6000);
    assert_eq!(snapshot.history.len(), 3);
    assert_eq!(snapshot.history[0].puzzle.id, PuzzleId::new("p3"));
    assert_eq!(snapshot.history[0].outcome, PuzzleOutcome::Solved);
    assert_eq!(snapshot.history[1].puzzle.id, PuzzleId::new("p2"));
    assert_eq!(snapshot.history[1].outcome, PuzzleOutcome::Failed);
    assert_eq!(snapshot.history[2].elapsed_ms, 2000);

    let before = snapshot.progress;
    let effects = flow.apply(PuzzleAction::OpenHistory(1), Duration::from_millis(6300));
    assert!(effects.is_empty());
    let reopened = flow.snapshot();
    assert_eq!(reopened.board.as_ref().unwrap().id, PuzzleId::new("p2"));
    assert_eq!(reopened.progress, before);
    assert_eq!(reopened.history.len(), 3);
    flow.apply(
        PuzzleAction::FinishOpponentMove,
        Duration::from_millis(6400),
    );
    flow.apply(
        PuzzleAction::SubmitMove("d7d5".into()),
        Duration::from_millis(6500),
    );
    let after = flow.snapshot();
    assert_eq!(after.progress, before);
    assert_eq!(after.history.len(), 3);
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Failed)
    );
}

#[test]
fn acceptance_restart_preserves_puzzle_filter_numbers_and_failed_save_recovers() {
    let store = Arc::new(MemoryStore::new());
    let sessions = Arc::new(FakeSessions::default());
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
    ];
    let db = FakeDatabase::new(items);
    let mut flow = SolvePuzzles::new(db.clone(), sessions.clone()).with_store(store.clone());
    let filter = PuzzleFilter::new(RatingRange {
        min: Rating::new(1100),
        max: Rating::new(1400),
    });
    let effects = flow.apply(PuzzleAction::SetFilter(filter.clone()), Duration::ZERO);
    drive_effects(&mut flow, effects, Duration::ZERO);
    start_tab(&mut flow, "/tmp/accept-restart.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(500),
    );
    next_tab(&mut flow, Duration::from_millis(600));
    let effects = flow.apply(PuzzleAction::SaveNow, Duration::from_millis(700));
    drive_effects(&mut flow, effects, Duration::from_millis(700));
    let before = flow.snapshot();
    assert_eq!(before.board.as_ref().unwrap().id, PuzzleId::new("p2"));
    assert_eq!(before.progress.solved, 1);

    // Reopening reads the same puzzle, filter and numbers.
    let mut reopened = SolvePuzzles::new(db, sessions.clone()).with_store(store.clone());
    let loaded = reopened.load_settings(store.as_ref());
    assert!(!loaded.replaced);
    assert_eq!(reopened.settings().filter(), filter);
    start_tab(
        &mut reopened,
        "/tmp/accept-restart.duckdb",
        Duration::from_millis(1000),
    );
    let restored = reopened.snapshot();
    assert_eq!(restored.board.as_ref().unwrap().id, PuzzleId::new("p2"));
    assert_eq!(restored.filter, filter);
    assert_eq!(restored.progress, before.progress);
    assert_eq!(restored.history.len(), before.history.len());

    // A failed save is visible and retried until the state reaches disk.
    reopened.apply(
        PuzzleAction::SubmitMove("d7d6".into()),
        Duration::from_millis(1050),
    );
    let effects = reopened.apply(PuzzleAction::SaveNow, Duration::from_millis(1100));
    *sessions.fail_write.lock().unwrap() = true;
    drive_effects(&mut reopened, effects, Duration::from_millis(1100));
    let failed = reopened.snapshot();
    assert!(failed.save_error.is_some());
    assert!(failed.can_retry_save);
    assert!(failed.save_pending);
    *sessions.fail_write.lock().unwrap() = false;
    let effects = reopened.apply(PuzzleAction::Timer, Duration::from_millis(1400));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Write(_)))
    );
    drive_effects(&mut reopened, effects, Duration::from_millis(1400));
    assert!(reopened.snapshot().save_error.is_none());
    assert!(!reopened.snapshot().save_pending);

    // Closing with a pending write hands out the last bytes and keeps them safe.
    let mut close_flow = SolvePuzzles::new(db2(items_for_close()), sessions.clone());
    start_tab(
        &mut close_flow,
        "/tmp/accept-close.duckdb",
        Duration::from_millis(2000),
    );
    let effects = close_flow.apply(PuzzleAction::Close, Duration::from_millis(2100));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Write(_)))
    );
    drive_effects(&mut close_flow, effects, Duration::from_millis(2100));
    let mut third = SolvePuzzles::new(db2(items_for_close()), sessions);
    start_tab(
        &mut third,
        "/tmp/accept-close.duckdb",
        Duration::from_millis(3000),
    );
    assert!(third.snapshot().board.is_some());
}

fn items_for_close() -> Vec<(Puzzle, Vec<String>)> {
    vec![(standard("close", "e2e4 e7e5", 1200), vec![])]
}

fn db2(items: Vec<(Puzzle, Vec<String>)>) -> Arc<FakeDatabase> {
    FakeDatabase::new(items)
}

#[test]
fn acceptance_exhausted_offers_start_over_and_change_filter() {
    let items = vec![(standard("only", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/accept-exhausted.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(100),
    );
    next_tab(&mut flow, Duration::from_millis(200));
    let ended = flow.snapshot();
    assert_eq!(ended.phase, PuzzleTabPhase::Ended(EndReason::AllShown));
    assert_eq!(ended.progress.solved, 1);
    let effects = flow.apply(PuzzleAction::StartOver, Duration::from_millis(300));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Next(_)))
    );
    drive_effects(&mut flow, effects, Duration::from_millis(300));
    let started = flow.snapshot();
    assert_eq!(started.phase, PuzzleTabPhase::Solving);
    assert_eq!(started.progress.solved, 0);
    assert_eq!(started.board.as_ref().unwrap().id, PuzzleId::new("only"));
}

#[test]
fn acceptance_analyse_hands_a_puzzle_pgn_to_an_open_game_effect() {
    let items = vec![(standard("analyse", "e2e4 e7e5 g1f3 b8c6", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/accept-analyse.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    let effects = flow.apply(PuzzleAction::Analyse, Duration::from_millis(10));
    let pgn = match effects.as_slice() {
        [PuzzleEffect::OpenGame { pgn }] => pgn.clone(),
        _ => panic!("expected one OpenGame effect"),
    };
    assert!(pgn.contains("[FEN \""));
    assert!(pgn.contains("1. e4 e5 2. Nf3 Nc6"));
    let parsed = kingfisher_domain::parse_pgn::parse_pgn(&pgn);
    assert_eq!(parsed.len(), 1);
    assert!(parsed[0].notes.is_empty());
}

#[test]
fn a_wrong_move_takes_back_only_the_wrong_move_and_keeps_result_metadata() {
    let items = vec![(
        parallel_three_solver_move_puzzle().tap(|puzzle| puzzle.themes = vec!["fork".into()]),
        vec!["fork".into()],
    )];
    let (mut flow, _db, _sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.hide_rating = true;
    flow.apply(PuzzleAction::SetSettings(settings), Duration::ZERO);
    start_tab(&mut flow, "/tmp/takeback.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(10),
    );
    flow.apply(
        PuzzleAction::SubmitMove("b8c6".into()),
        Duration::from_millis(20),
    );
    let before_wrong = flow.snapshot().board.as_ref().unwrap().clone();
    assert_eq!(before_wrong.rating, None);
    assert!(before_wrong.themes.is_empty());
    assert_eq!(before_wrong.played.len(), 5);
    flow.apply(
        PuzzleAction::SubmitMove("a7a5".into()),
        Duration::from_millis(30),
    );
    let wrong = flow.snapshot();
    assert_eq!(wrong.progress.wrong, 1);
    assert!(wrong.wrong_move_pending);
    assert_eq!(
        wrong.board.as_ref().and_then(|board| board.outcome),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(
        wrong.board.as_ref().and_then(|board| board.rating),
        Some(Rating::new(1200))
    );
    flow.apply(PuzzleAction::Timer, Duration::from_millis(700));
    let back = flow.snapshot();
    let board = back.board.as_ref().unwrap();
    assert!(!back.wrong_move_pending);
    assert_eq!(back.progress.wrong, 1);
    assert_eq!(back.history.len(), 1);
    assert_eq!(board.played.len(), 5);
    assert_eq!(board.played.last().unwrap().uci, "f1b5");
    assert_eq!(board.position, before_wrong.position);
    assert_eq!(board.outcome, Some(PuzzleOutcome::Failed));
    assert_eq!(board.rating, Some(Rating::new(1200)));
    assert_eq!(board.themes, vec!["fork".to_owned()]);
    assert!(back.can_move);
    assert!(back.can_hint);
    assert!(back.can_reveal);
    assert!(!back.can_replay_solution);
}

fn parallel_three_solver_move_puzzle() -> Puzzle {
    standard("three", "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6", 1200)
}

#[test]
fn solved_with_help_allows_solution_steps_and_never_offers_a_failing_reveal() {
    let items = vec![(standard("help", "e2e4 e7e5 g1f3 b8c6", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/help-capabilities.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    flow.apply(PuzzleAction::Hint, Duration::from_millis(10));
    flow.apply(PuzzleAction::Hint, Duration::from_millis(20));
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(30),
    );
    flow.apply(
        PuzzleAction::SubmitMove("b8c6".into()),
        Duration::from_millis(40),
    );
    let solved = flow.snapshot();
    assert_eq!(
        solved.board.as_ref().and_then(|board| board.outcome),
        Some(PuzzleOutcome::SolvedWithHelp)
    );
    assert!(solved.can_replay_solution);
    assert!(solved.can_step_back);
    assert!(!solved.can_step_forward);
    assert!(solved.can_step_start);
    assert!(!solved.can_step_end);
    assert!(!solved.can_reveal);
    assert!(!solved.can_hint);
    assert!(solved.can_next);
    flow.apply(PuzzleAction::ReplayBack, Duration::from_millis(50));
    let back = flow.snapshot();
    assert_eq!(
        back.board.as_ref().and_then(|board| board.replaying),
        Some(3)
    );
    assert!(back.can_step_back);
    assert!(back.can_step_forward);
    assert!(back.can_step_start);
    assert!(back.can_step_end);
    flow.apply(PuzzleAction::ReplayForward, Duration::from_millis(60));
    let end = flow.snapshot();
    assert_eq!(
        end.board.as_ref().and_then(|board| board.replaying),
        Some(4)
    );
    assert!(!end.can_step_forward);
    flow.apply(PuzzleAction::ReplayStart, Duration::from_millis(70));
    let start = flow.snapshot();
    assert_eq!(
        start.board.as_ref().and_then(|board| board.replaying),
        Some(0)
    );
    assert!(!start.can_step_back);
    assert!(!start.can_step_start);
    flow.apply(PuzzleAction::ReplayEnd, Duration::from_millis(80));
    assert_eq!(
        flow.snapshot()
            .board
            .as_ref()
            .and_then(|board| board.replaying),
        Some(4)
    );
}

#[test]
fn dismissing_a_save_error_keeps_an_unrelated_action_error_visible() {
    let items = vec![(standard("dismiss", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    let path = "/tmp/dismiss-error.duckdb";
    start_tab(&mut flow, path, Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::from_millis(5));
    flow.apply(
        PuzzleAction::SubmitMove("not-a-move".into()),
        Duration::from_millis(10),
    );
    assert_eq!(flow.snapshot().error, Some(SolvePuzzlesError::IllegalMove));
    *sessions.fail_write.lock().unwrap() = true;
    let effects = flow.apply(PuzzleAction::Timer, Duration::from_millis(300));
    let write = effects
        .into_iter()
        .find_map(|effect| match effect {
            PuzzleEffect::Write(request) => Some(request),
            _ => None,
        })
        .expect("debounced write");
    let result = write.run();
    let effects = flow.apply(
        PuzzleAction::WriteResult(result),
        Duration::from_millis(300),
    );
    assert!(effects.is_empty());
    let both = flow.snapshot();
    assert!(both.save_error.is_some());
    assert_eq!(both.error, Some(SolvePuzzlesError::IllegalMove));
    assert!(both.can_dismiss_save_error);
    flow.apply(PuzzleAction::DismissSaveError, Duration::from_millis(310));
    let dismissed = flow.snapshot();
    assert!(dismissed.save_error.is_none());
    assert_eq!(dismissed.error, Some(SolvePuzzlesError::IllegalMove));
    flow.apply(PuzzleAction::DismissError, Duration::from_millis(320));
    assert!(flow.snapshot().error.is_none());
}

#[test]
fn pause_resume_and_hidden_deadlines_keep_the_owner_clock_authoritative() {
    let items = vec![(standard("clock", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/clock.duckdb", Duration::ZERO);
    assert_eq!(flow.next_deadline(), Some(Duration::from_millis(220)));
    flow.apply(PuzzleAction::Timer, Duration::from_millis(220));
    assert!(!flow.snapshot().opponent_moving);
    assert_eq!(flow.next_deadline(), Some(Duration::from_millis(300)));
    let effects = flow.apply(PuzzleAction::Timer, Duration::from_millis(300));
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, PuzzleEffect::Write(_)))
    );
    drive_effects(&mut flow, effects, Duration::from_millis(300));
    assert_eq!(flow.next_deadline(), None);

    flow.apply(PuzzleAction::Pause, Duration::from_millis(5_000));
    let paused = flow.snapshot();
    assert_eq!(paused.elapsed_ms, 5_000);
    assert!(!paused.clock_running);
    flow.apply(PuzzleAction::Resume, Duration::from_millis(20_000));
    assert!(flow.snapshot().clock_running);
    assert_eq!(flow.snapshot().elapsed_ms, 5_000);
    flow.apply(
        PuzzleAction::SubmitMove("e7e5".into()),
        Duration::from_millis(25_000),
    );
    let finished = flow.snapshot();
    assert_eq!(finished.progress.solved, 1);
    assert_eq!(finished.progress.total_time_ms, 10_000);
    assert_eq!(finished.history[0].elapsed_ms, 10_000);
    assert!(!finished.clock_running);
}

#[derive(Default)]
struct FlakyStore {
    fail: AtomicBool,
    inner: MemoryStore,
}

impl ChoiceStore for FlakyStore {
    fn read(&self, key: &str) -> Option<String> {
        self.inner.read(key)
    }

    fn write(&self, key: &str, json: &str) -> Result<(), StoreError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(StoreError::ReadOnly);
        }
        self.inner.write(key, json)
    }
}

#[test]
fn settings_save_failures_are_reported_and_cleared_by_a_successful_write() {
    let store = Arc::new(FlakyStore::default());
    let items = vec![(standard("flaky", "e2e4 e7e5", 1200), vec![])];
    let db = FakeDatabase::new(items);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db, sessions).with_store(store.clone());
    let first = PuzzleSettings {
        progressive: true,
        ..PuzzleSettings::default()
    };
    store.fail.store(true, Ordering::SeqCst);
    let mut effects = flow.apply(PuzzleAction::SetSettings(first), Duration::ZERO);
    let failed = match effects.pop() {
        Some(PuzzleEffect::SaveSettings(request)) => request,
        _ => panic!("expected save"),
    };
    assert!(effects.is_empty());
    let result = failed.run();
    assert!(matches!(
        result.outcome,
        Err(SolvePuzzlesError::SettingsStorage(_))
    ));
    let effects = flow.apply(
        PuzzleAction::SettingsSaveResult(result),
        Duration::from_millis(1),
    );
    assert!(effects.is_empty());
    assert!(matches!(
        flow.snapshot().error,
        Some(SolvePuzzlesError::SettingsStorage(_))
    ));
    let mut effects = flow.apply(
        PuzzleAction::SetSettings(PuzzleSettings {
            progressive: true,
            auto_next: true,
            ..PuzzleSettings::default()
        }),
        Duration::from_millis(2),
    );
    let second = match effects.pop() {
        Some(PuzzleEffect::SaveSettings(request)) => request,
        _ => panic!("expected retry save"),
    };
    let result = second.run();
    assert!(matches!(
        result.outcome,
        Err(SolvePuzzlesError::SettingsStorage(_))
    ));
    let effects = flow.apply(
        PuzzleAction::SettingsSaveResult(result),
        Duration::from_millis(3),
    );
    assert!(effects.is_empty());
    store.fail.store(false, Ordering::SeqCst);
    let mut effects = flow.apply(
        PuzzleAction::SetSettings(PuzzleSettings {
            progressive: true,
            auto_next: true,
            hide_rating: true,
            ..PuzzleSettings::default()
        }),
        Duration::from_millis(4),
    );
    let third = match effects.pop() {
        Some(PuzzleEffect::SaveSettings(request)) => request,
        _ => panic!("expected successful save"),
    };
    let result = third.run();
    assert!(result.outcome.is_ok());
    let effects = flow.apply(
        PuzzleAction::SettingsSaveResult(result),
        Duration::from_millis(5),
    );
    assert!(effects.is_empty());
    assert!(flow.snapshot().error.is_none());
}

#[test]
fn action_dispatch_covers_no_database_errors_pauses_and_notice_dismissal() {
    let mut empty = SolvePuzzles::new(
        FakeDatabase::new(Vec::new()),
        Arc::new(FakeSessions::default()),
    );
    assert!(matches!(
        empty
            .apply(
                PuzzleAction::SetSettings(PuzzleSettings {
                    range: RatingRange {
                        min: Rating::new(1500),
                        max: Rating::new(1000)
                    },
                    ..PuzzleSettings::default()
                }),
                Duration::ZERO
            )
            .as_slice(),
        []
    ));
    assert!(empty.snapshot().error.is_some());
    empty.apply(PuzzleAction::Pause, Duration::ZERO);
    empty.apply(PuzzleAction::Resume, Duration::ZERO);
    assert!(
        empty
            .apply(PuzzleAction::DeleteDatabase, Duration::ZERO)
            .is_empty()
    );
    assert!(empty.snapshot().error.is_some());
    assert!(
        empty
            .apply(PuzzleAction::Analyse, Duration::ZERO)
            .is_empty()
    );
    assert_eq!(empty.snapshot().error, Some(SolvePuzzlesError::NoPuzzle));
    assert!(empty.apply(PuzzleAction::Hint, Duration::ZERO).is_empty());
    assert!(
        empty
            .apply(PuzzleAction::RevealSolution, Duration::ZERO)
            .is_empty()
    );
    assert!(empty.apply(PuzzleAction::Replay, Duration::ZERO).is_empty());
    assert!(
        empty
            .apply(PuzzleAction::StartOver, Duration::ZERO)
            .is_empty()
    );
    assert!(
        empty
            .apply(PuzzleAction::OpenHistory(0), Duration::ZERO)
            .is_empty()
    );
    let invalid_filter = PuzzleFilter::new(RatingRange {
        min: Rating::new(1000),
        max: Rating::new(1500),
    })
    .with_themes(vec!["\0".into()]);
    assert!(
        empty
            .apply(PuzzleAction::SetFilter(invalid_filter), Duration::ZERO)
            .is_empty()
    );
    assert!(empty.snapshot().error.is_some());

    let items = vec![
        (puzzle("bad-line", START_FEN, "e2e4 e7e4", 1200), vec![]),
        (standard("good", "e2e4 e7e5", 1200), vec![]),
    ];
    assert!(empty.apply(PuzzleAction::Close, Duration::ZERO).is_empty());
    let (mut flow, db, _sessions) = setup(items);
    let opening = flow.apply(
        PuzzleAction::OpenDatabase(PathBuf::from("/tmp/no-db.duckdb")),
        Duration::ZERO,
    );
    assert!(!opening.is_empty());
    assert_eq!(flow.snapshot().phase, PuzzleTabPhase::Opening);
    let mut effects = flow.apply(
        PuzzleAction::OpenDatabase(PathBuf::from("/tmp/notice.duckdb")),
        Duration::ZERO,
    );
    let open_request = match effects.pop() {
        Some(PuzzleEffect::Open(request)) => request,
        _ => panic!("expected open request"),
    };
    let open_result = open_request.run(&Cancel::new());
    let mut effects = flow.apply(
        PuzzleAction::OpenResult(Box::new(open_result)),
        Duration::ZERO,
    );
    let next_request = match effects.pop() {
        Some(PuzzleEffect::Next(request)) => request,
        _ => panic!("expected next request"),
    };
    assert!(effects.is_empty());
    let next_result = next_request.run(&Cancel::new());
    let effects = flow.apply(
        PuzzleAction::NextResult(Box::new(next_result)),
        Duration::ZERO,
    );
    assert!(effects.is_empty());
    assert_eq!(
        flow.notice(),
        Some(&SessionNotice::DamagedPuzzles { count: 1 })
    );
    assert!(
        flow.apply(PuzzleAction::DismissNotice, Duration::ZERO)
            .is_empty()
    );
    assert!(flow.notice().is_none());

    flow.apply(PuzzleAction::Pause, Duration::from_secs(1));
    flow.apply(PuzzleAction::Pause, Duration::from_secs(2));
    flow.apply(PuzzleAction::Resume, Duration::from_secs(3));
    flow.apply(PuzzleAction::Resume, Duration::from_secs(4));
    assert_eq!(flow.snapshot().elapsed_ms, 2_000);
    flow.apply(PuzzleAction::Pause, Duration::from_secs(4));
    assert_eq!(flow.snapshot().elapsed_ms, 2_000);

    db.set_delete_error(Some(SolvePuzzlesError::DatabaseFailed("no".into())));
    let mut effects = flow.apply(PuzzleAction::DeleteDatabase, Duration::from_millis(10));
    let delete_request = match effects.pop() {
        Some(PuzzleEffect::Delete(request)) => request,
        _ => panic!("expected delete"),
    };
    assert!(effects.is_empty());
    let delete_result = delete_request.run(&Cancel::new());
    let effects = flow.apply(
        PuzzleAction::DeleteResult(delete_result),
        Duration::from_millis(20),
    );
    assert!(effects.is_empty());
    assert!(matches!(
        flow.snapshot().error,
        Some(SolvePuzzlesError::DatabaseFailed(_))
    ));
}

#[test]
fn settings_saves_return_an_effect_and_keep_only_the_newest_value_in_order() {
    let store = Arc::new(MemoryStore::new());
    let items = vec![(standard("save", "e2e4 e7e5", 1200), vec![])];
    let db = FakeDatabase::new(items);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db, sessions).with_store(store.clone());
    let first = PuzzleSettings {
        progressive: true,
        ..PuzzleSettings::default()
    };
    let mut effects = flow.apply(PuzzleAction::SetSettings(first), Duration::ZERO);
    let request = match effects.pop() {
        Some(PuzzleEffect::SaveSettings(request)) => request,
        _ => panic!("expected one SaveSettings effect"),
    };
    assert!(effects.is_empty());
    assert!(store.read(SETTINGS_KEY).is_none());
    let second = PuzzleSettings {
        progressive: true,
        auto_next: true,
        ..PuzzleSettings::default()
    };
    let effects = flow.apply(
        PuzzleAction::SetSettings(second.clone()),
        Duration::from_millis(1),
    );
    assert!(effects.is_empty());
    let result = request.run();
    let mut effects = flow.apply(
        PuzzleAction::SettingsSaveResult(result),
        Duration::from_millis(2),
    );
    let next = match effects.pop() {
        Some(PuzzleEffect::SaveSettings(request)) => request,
        _ => panic!("expected the waiting SaveSettings effect"),
    };
    assert_eq!(next.settings, second);
    assert!(effects.is_empty());
    let result = next.run();
    flow.apply(
        PuzzleAction::SettingsSaveResult(result),
        Duration::from_millis(3),
    );
    let stored = store.read(SETTINGS_KEY).unwrap();
    assert!(stored.contains("\"auto_next\":true"));
    let before = flow.settings().clone();
    flow.apply(
        PuzzleAction::SettingsSaveResult(SettingsSaveResult {
            job: 0,
            outcome: Err(SolvePuzzlesError::SettingsStorage("stale".into())),
        }),
        Duration::from_millis(4),
    );
    assert_eq!(flow.settings(), &before);
    assert!(flow.snapshot().error.is_none());
}

impl PuzzleFilter {
    pub(crate) fn with_themes(mut self, themes: Vec<String>) -> Self {
        self.themes = themes;
        self
    }
}

impl PuzzleSession {
    pub(crate) fn with_results(
        filter: PuzzleFilter,
        seed: u64,
        results: BTreeMap<PuzzleId, PuzzleOutcome>,
    ) -> Self {
        let excluded = Arc::new(results.keys().cloned().collect());
        Self {
            state: PuzzleState::Ended(EndReason::NotStarted),
            filter,
            seed,
            cursor: 0,
            results,
            excluded,
            progress: PuzzleProgress::default(),
            history: Vec::new(),
        }
    }
}

fn verdict(flow: &SolvePuzzles) -> Option<PuzzleVerdict> {
    flow.snapshot().board.as_ref().unwrap().verdict
}

#[test]
fn the_verdict_follows_the_attempt_and_the_first_result_stays_counted() {
    let items = vec![(parallel_three_solver_move_puzzle(), vec![])];
    let (mut flow, _db, _sessions) = setup(items);
    start_tab(&mut flow, "/tmp/verdict.duckdb", Duration::ZERO);
    flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
    assert_eq!(verdict(&flow), None);
    let at = Duration::from_millis;
    flow.apply(PuzzleAction::SubmitMove("e7e6".into()), at(10));
    assert_eq!(verdict(&flow), Some(PuzzleVerdict::WrongMove));
    flow.apply(PuzzleAction::Timer, at(700));
    assert_eq!(verdict(&flow), Some(PuzzleVerdict::TryAgain));
    flow.apply(PuzzleAction::SubmitMove("e7e5".into()), at(710));
    assert_eq!(verdict(&flow), None);
    flow.apply(PuzzleAction::SubmitMove("b8c6".into()), at(720));
    flow.apply(PuzzleAction::SubmitMove("a7a6".into()), at(730));
    assert_eq!(verdict(&flow), Some(PuzzleVerdict::SolvedAfterFailure));
    let snapshot = flow.snapshot();
    assert_eq!((snapshot.progress.solved, snapshot.progress.wrong), (0, 1));

    // A puzzle reopened from the results starts without a verdict.
    flow.apply(PuzzleAction::OpenHistory(0), at(740));
    assert_eq!(verdict(&flow), None);
    flow.apply(PuzzleAction::RevealSolution, at(750));
    assert_eq!(verdict(&flow), Some(PuzzleVerdict::SolutionShown));
}

#[test]
fn a_clean_and_a_helped_solution_have_their_own_verdict() {
    for (hint, expected) in [
        (false, PuzzleVerdict::Solved),
        (true, PuzzleVerdict::SolvedWithHelp),
    ] {
        let (mut flow, _db, _sessions) = setup(vec![(standard("one", "e2e4 e7e5", 1200), vec![])]);
        start_tab(&mut flow, "/tmp/verdict-clean.duckdb", Duration::ZERO);
        flow.apply(PuzzleAction::FinishOpponentMove, Duration::ZERO);
        if hint {
            flow.apply(PuzzleAction::Hint, Duration::ZERO);
        }
        flow.apply(PuzzleAction::SubmitMove("e7e5".into()), Duration::ZERO);
        assert_eq!(verdict(&flow), Some(expected));
    }
}
