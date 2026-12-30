//! Tests of the puzzle solving state machine and ports.

#![allow(
    clippy::cognitive_complexity,
    clippy::field_reassign_with_default,
    reason = "behaviour tests assert complete multi-step scenarios"
)]
#![allow(
    clippy::too_many_lines,
    reason = "behaviour tests follow whole multi-step flows"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::remember_choice::MemoryStore;
use shakmaty::Position;

use super::*;

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

struct FakeDatabase {
    puzzles: Mutex<Vec<(Puzzle, Vec<String>)>>,
    queries: Mutex<Vec<(PuzzleFilter, u64, u64)>>,
    next_error: Mutex<Option<SolvePuzzlesError>>,
    deleted: Mutex<Vec<PathBuf>>,
}

impl FakeDatabase {
    fn new(items: Vec<(Puzzle, Vec<String>)>) -> Arc<Self> {
        Arc::new(Self {
            puzzles: Mutex::new(items),
            queries: Mutex::new(Vec::new()),
            next_error: Mutex::new(None),
            deleted: Mutex::new(Vec::new()),
        })
    }

    fn set_next_error(&self, error: Option<SolvePuzzlesError>) {
        *self.next_error.lock().unwrap() = error;
    }

    fn queries(&self) -> Vec<(PuzzleFilter, u64, u64)> {
        self.queries.lock().unwrap().clone()
    }
}

impl PuzzleDatabasePort for FakeDatabase {
    fn info(&self, _database: &Path) -> Result<PuzzleDatabaseInfo, SolvePuzzlesError> {
        let puzzles = self.puzzles.lock().unwrap();
        let count = puzzles.len() as u64;
        let min = puzzles.iter().map(|item| item.0.rating).min();
        let max = puzzles.iter().map(|item| item.0.rating).max();
        Ok(PuzzleDatabaseInfo {
            puzzle_count: count,
            rating_range: min.zip(max).map(|(min, max)| RatingRange { min, max }),
            themes: Vec::new(),
        })
    }

    fn next_puzzle(
        &self,
        query: NextPuzzleQuery<'_>,
    ) -> Result<Option<NextPuzzle>, SolvePuzzlesError> {
        self.queries
            .lock()
            .unwrap()
            .push((query.filter.clone(), query.seed, query.cursor));
        if let Some(error) = self.next_error.lock().unwrap().clone() {
            return Err(error);
        }
        let puzzles = self.puzzles.lock().unwrap();
        let mut cursor = query.cursor;
        while let Some((puzzle, themes)) = puzzles.get(cursor as usize) {
            cursor += 1;
            let rating = puzzle.rating.value();
            if rating >= query.filter.range.min.value()
                && rating <= query.filter.range.max.value()
                && query
                    .filter
                    .themes
                    .iter()
                    .all(|wanted| themes.iter().any(|theme| theme == wanted))
            {
                return Ok(Some(NextPuzzle {
                    puzzle: puzzle.clone(),
                    next_cursor: cursor,
                }));
            }
        }
        Ok(None)
    }

    fn delete_database(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        self.deleted.lock().unwrap().push(database.to_path_buf());
        self.puzzles.lock().unwrap().clear();
        Ok(())
    }
}

#[derive(Default)]
struct FakeSessions {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    backups: Mutex<Vec<PathBuf>>,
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

fn open(flow: &mut SolvePuzzles, sessions: &FakeSessions, path: &str) {
    flow.open_database(Path::new(path), 7).unwrap();
    let _ = sessions;
}

#[test]
fn settings_round_trip_validate_and_use_the_choice_store() {
    let store = MemoryStore::new();
    let loaded = PuzzleSettings::load(&store);
    let defaults = loaded.settings;
    assert_eq!(defaults, PuzzleSettings::default());
    assert!(!loaded.replaced);
    assert_eq!(defaults.range.min.value(), 1000);
    assert_eq!(defaults.range.max.value(), 1500);

    let custom = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1200),
            max: Rating::new(1700),
        },
        themes: vec!["mate".into(), "endgame".into()],
        progressive: true,
        hide_rating: true,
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
fn wrong_move_hint_solution_replay_and_result_immutability() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec!["opening".into()]),
        (standard("p2", "d2d4 d7d5", 1300), vec!["endgame".into()]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    open(&mut flow, &sessions, "/tmp/puzzles.duckdb");
    assert!(flow.next_puzzle().unwrap().is_some());
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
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
        flow.session().unwrap().state().attempt().unwrap().played()[0].uci,
        "e2e4"
    );

    assert_eq!(
        flow.submit_move("e7e4"),
        Err(SolvePuzzlesError::IllegalMove)
    );
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(flow.submit_move("e7e6"), Ok(MoveResult::Wrong));
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(flow.submit_move("e7e5"), Err(SolvePuzzlesError::NotWaiting));
    assert_eq!(flow.hint(), Err(SolvePuzzlesError::NotWaiting));

    flow.replay().unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(
        flow.submit_move("e7e5"),
        Ok(MoveResult::Correct { finished: true })
    );
    assert!(matches!(flow.state(), Some(PuzzleState::Solved(_))));
    // The first recorded result stays even after replaying and solving again.
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(flow.reveal_solution(), Err(SolvePuzzlesError::NotWaiting));

    assert!(flow.next_puzzle().unwrap().is_some());
    assert_eq!(
        flow.session()
            .unwrap()
            .state()
            .attempt()
            .unwrap()
            .puzzle()
            .id,
        PuzzleId::new("p2")
    );
    assert_eq!(flow.hint(), Ok(HintStep::Piece));
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    let attempt = flow.session().unwrap().state().attempt().unwrap();
    assert_eq!(attempt.hint(), HintStep::Piece);
    assert!(attempt.was_helped());
    assert_eq!(flow.hint(), Ok(HintStep::Target));
    assert_eq!(flow.hint(), Ok(HintStep::Solution));
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Failed)
    );
    // The shown solution ends at the final position with every move played.
    let attempt = flow.session().unwrap().state().attempt().unwrap();
    assert_eq!(attempt.played().len(), 2);
    assert_eq!(attempt.hint(), HintStep::Solution);
}

#[test]
fn hint_then_correct_move_is_solved_with_help() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    open(&mut flow, &sessions, "/tmp/puzzles.duckdb");
    let _ = flow.next_puzzle().unwrap();
    assert_eq!(flow.hint(), Ok(HintStep::Piece));
    assert_eq!(
        flow.submit_move("e7e5"),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::SolvedWithHelp)
    );
    assert_eq!(
        flow.session().unwrap().state().outcome(),
        Some(PuzzleOutcome::SolvedWithHelp)
    );
}

#[test]
fn multi_move_lines_play_the_opponent_reply_and_accept_mate_alternatives() {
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
    ];
    let (mut flow, db, sessions) = setup(items);
    open(&mut flow, &sessions, "/tmp/puzzles.duckdb");
    let _ = flow.next_puzzle().unwrap();
    assert_eq!(
        flow.submit_move("e7e5"),
        Ok(MoveResult::Correct { finished: false })
    );
    let attempt = flow.session().unwrap().state().attempt().unwrap();
    assert_eq!(attempt.played().len(), 3);
    assert_eq!(attempt.played()[2].uci, "g1f3");
    assert_eq!(attempt.position().turn(), shakmaty::Color::Black);
    assert_eq!(
        flow.submit_move("b8c6"),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("line")),
        Some(PuzzleOutcome::Solved)
    );

    let _ = flow.next_puzzle().unwrap();
    assert_eq!(
        flow.submit_move("c1c8"),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("mate")),
        Some(PuzzleOutcome::Solved)
    );
    let queries = db.queries();
    assert_eq!(queries.len(), 2);
}

#[test]
fn black_puzzles_castling_promotion_and_en_passant_start_fens_work() {
    let ep_fen = "rnbqkbnr/ppp1pppp/8/8/3pP3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
    let items = vec![
        (
            puzzle(
                "black",
                "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
                "e7e5 g1f3",
                1200,
            ),
            vec![],
        ),
        (
            puzzle(
                "castling",
                "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
                "e1g1 e8e7",
                1200,
            ),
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
        (puzzle("ep", ep_fen, "d4e3 g1f3", 1200), vec![]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    open(&mut flow, &sessions, "/tmp/puzzles.duckdb");

    let _ = flow.next_puzzle().unwrap();
    assert_eq!(
        flow.submit_move("g1f3"),
        Ok(MoveResult::Correct { finished: true })
    );

    let _ = flow.next_puzzle().unwrap();
    assert_eq!(
        flow.submit_move("e8e7"),
        Ok(MoveResult::Correct { finished: true })
    );

    let _ = flow.next_puzzle().unwrap();
    assert_eq!(
        flow.submit_move("a2a1n"),
        Ok(MoveResult::Correct { finished: true })
    );

    let _ = flow.next_puzzle().unwrap();
    let after_setup = flow.session().unwrap().state().attempt().unwrap();
    assert_eq!(after_setup.played()[0].uci, "d4e3");
    assert_eq!(
        flow.submit_move("g1f3"),
        Ok(MoveResult::Correct { finished: true })
    );
}

#[test]
fn progressive_mode_raises_after_success_and_lowers_after_failure() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1500), vec!["a".into()]),
        (standard("p2", "d2d4 d7d5", 1500), vec!["a".into()]),
        (standard("p3", "c2c4 c7c5", 1300), vec!["b".into()]),
    ];
    let (mut flow, db, sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings).unwrap();
    open(&mut flow, &sessions, "/tmp/puzzles.duckdb");
    let _ = flow.next_puzzle().unwrap();
    flow.submit_move("e7e5").unwrap();
    // Next range comes from the solved 1500 puzzle: 1550..1600.
    assert!(flow.next_puzzle().unwrap().is_none());
    assert_eq!(flow.settings().range.min.value(), 1550);
    assert_eq!(flow.settings().range.max.value(), 1600);
    assert_eq!(flow.session().unwrap().filter().range.min.value(), 1550);

    // Change back to a broad range, fail, and check the lowered window.
    flow.apply_filter(PuzzleFilter {
        range: RatingRange {
            min: Rating::new(1000),
            max: Rating::new(2000),
        },
        themes: vec!["b".into()],
    })
    .unwrap();
    let _ = flow.next_puzzle().unwrap();
    flow.submit_move("c7c6").unwrap();
    assert!(flow.next_puzzle().unwrap().is_none());
    assert_eq!(flow.settings().range.min.value(), 1200);
    assert_eq!(flow.settings().range.max.value(), 1250);
    let queries = db.queries();
    assert!(queries.iter().any(|(filter, _, _)| {
        filter.range
            == RatingRange {
                min: Rating::new(1550),
                max: Rating::new(1600),
            }
    }));
}

#[test]
fn filter_changes_mid_puzzle_reset_the_attempt_and_keep_results() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec!["mate".into()]),
        (standard("p2", "d2d4 d7d5", 1900), vec!["endgame".into()]),
    ];
    let (mut flow, db, sessions) = setup(items);
    flow.set_settings(PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1000),
            max: Rating::new(2000),
        },
        ..PuzzleSettings::default()
    })
    .unwrap();
    open(&mut flow, &sessions, "/tmp/puzzles.duckdb");
    let _ = flow.next_puzzle().unwrap();
    flow.submit_move("e7e5").unwrap();
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Solved)
    );
    let _ = flow.next_puzzle().unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));

    let new_filter = PuzzleFilter {
        range: RatingRange {
            min: Rating::new(1800),
            max: Rating::new(2000),
        },
        themes: vec!["endgame".into()],
    };
    flow.apply_filter(new_filter.clone()).unwrap();
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::FilterChanged))
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Solved)
    );
    assert_eq!(flow.settings().filter(), new_filter);
    // The changed filter is stored and the next fetch starts at cursor zero.
    let saved = sessions.get(Path::new("/tmp/puzzles.duckdb")).unwrap();
    assert!(String::from_utf8_lossy(&saved).contains("endgame"));
    assert!(flow.next_puzzle().unwrap().is_some());
    let queries = db.queries();
    let (filter, _, cursor) = queries.last().unwrap();
    assert_eq!(filter, &new_filter);
    assert_eq!(*cursor, 0);
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p2"));

    // Invalid settings and filters are refused without touching state.
    let mut invalid = PuzzleSettings::default();
    invalid.range = RatingRange {
        min: Rating::new(2000),
        max: Rating::new(1000),
    };
    assert_eq!(
        flow.set_settings(invalid),
        Err(SolvePuzzlesError::InvalidSettings)
    );
    assert_eq!(flow.settings().filter(), new_filter);
    assert_eq!(
        flow.apply_filter(PuzzleFilter {
            range: RatingRange {
                min: Rating::new(2000),
                max: Rating::new(1000),
            },
            themes: Vec::new(),
        }),
        Err(SolvePuzzlesError::InvalidSettings)
    );
    // Changing only hide_rating does not reset the running puzzle.
    let mut quiet = flow.settings().clone();
    quiet.hide_rating = true;
    flow.set_settings(quiet.clone()).unwrap();
    assert_eq!(flow.settings(), &quiet);
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
}

#[test]
fn sessions_survive_restart_and_unreadable_or_newer_files_are_handled() {
    let database_path = Path::new("/tmp/restart.duckdb");
    let items = vec![
        (standard("p1", "e2e4 e7e5 g1f3 b8c6", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1200), vec![]),
    ];
    let db = FakeDatabase::new(items);
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db.clone(), sessions.clone());
    flow.open_database(database_path, 99).unwrap();
    let _ = flow.next_puzzle().unwrap();
    flow.submit_move("e7e5").unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));

    let mut reopened = SolvePuzzles::new(db.clone(), sessions.clone());
    reopened.open_database(database_path, 123).unwrap();
    assert_eq!(reopened.current().unwrap().id, PuzzleId::new("p1"));
    assert_eq!(
        reopened
            .session()
            .unwrap()
            .state()
            .attempt()
            .unwrap()
            .played()
            .len(),
        3
    );
    assert_eq!(
        reopened.submit_move("b8c6"),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(reopened.session().unwrap().seed(), 99);

    // An unreadable session file is moved aside and reported once.
    sessions.put(database_path, b"not json");
    let mut after_broken = SolvePuzzles::new(db.clone(), sessions.clone());
    after_broken.open_database(database_path, 5).unwrap();
    assert!(matches!(
        after_broken.notice(),
        Some(SessionNotice::UnreadableFile { backup }) if backup.to_string_lossy().contains("unreadable")
    ));
    assert_eq!(
        after_broken.state(),
        Some(&PuzzleState::Ended(EndReason::NotStarted))
    );
    assert_eq!(sessions.backups.lock().unwrap().len(), 1);
    assert!(after_broken.next_puzzle().unwrap().is_some());

    // A newer session file stays untouched and all changes stay in memory.
    let newer = br#"{"version": 9, "anything": true}"#;
    sessions.put(database_path, newer);
    let mut newer_flow = SolvePuzzles::new(db, sessions.clone());
    newer_flow.open_database(database_path, 8).unwrap();
    assert_eq!(
        newer_flow.notice(),
        Some(&SessionNotice::NewerFormat { version: 9 })
    );
    assert!(newer_flow.next_puzzle().unwrap().is_some());
    newer_flow.submit_move("e7e5").unwrap();
    assert_eq!(sessions.get(database_path).unwrap(), newer);
    assert_eq!(sessions.backups.lock().unwrap().len(), 1);
    newer_flow.delete_database().unwrap();
    assert_eq!(sessions.get(database_path).unwrap(), newer);
}

#[test]
fn corrupt_session_contents_are_quarantined() {
    let db = FakeDatabase::new(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let sessions = Arc::new(FakeSessions::default());
    let path = Path::new("/tmp/corrupt.duckdb");
    let cases: Vec<Vec<u8>> = vec![
        b"[]".to_vec(),
        br#"{"version":1}"#.to_vec(),
        br#"{"version":0}"#.to_vec(),
        br#"{"version":1,"seed":1,"cursor":0,"filter":{"range":{"min":1000,"max":1500},"themes":[]},"results":{}}"#.to_vec(),
    ];
    for bytes in cases {
        sessions.put(path, &bytes);
        let mut flow = SolvePuzzles::new(db.clone(), sessions.clone());
        flow.open_database(path, 1).unwrap();
        assert!(matches!(
            flow.notice(),
            Some(SessionNotice::UnreadableFile { .. })
        ));
    }
    // A stored session with an illegal played move is unreadable too.
    let bad_moves = br#"{"version":1,"seed":1,"cursor":1,"filter":{"range":{"min":1000,"max":1500},"themes":[]},"results":{},"state":{"kind":"waiting","puzzle":{"id":"p1","fen":"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1","moves":"e2e4 e7e5","rating":1200,"rating_deviation":50,"popularity":80,"nb_plays":100},"played":["e2e4","z9z9"],"hint":"none","helped":false}}"#;
    sessions.put(path, bad_moves);
    let mut flow = SolvePuzzles::new(db, sessions);
    flow.open_database(path, 1).unwrap();
    assert!(matches!(
        flow.notice(),
        Some(SessionNotice::UnreadableFile { .. })
    ));
}

#[test]
fn deleting_while_open_clears_session_and_missing_or_replaced_databases_are_safe() {
    let items = vec![(standard("p1", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, db, sessions) = setup(items);
    let path = Path::new("/tmp/delete.duckdb");
    open(&mut flow, &sessions, "/tmp/delete.duckdb");
    let _ = flow.next_puzzle().unwrap();
    flow.delete_database().unwrap();
    assert_eq!(flow.database(), None);
    assert_eq!(flow.next_puzzle(), Err(SolvePuzzlesError::NoDatabase));
    assert_eq!(db.deleted.lock().unwrap().len(), 1);
    assert!(sessions.get(path).is_none());

    // Database failure on next leaves state unchanged and reports the error.
    let db2 = FakeDatabase::new(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let mut flow2 = SolvePuzzles::new(db2.clone(), sessions.clone());
    open(&mut flow2, &sessions, "/tmp/missing.duckdb");
    db2.set_next_error(Some(SolvePuzzlesError::DatabaseNotFound(PathBuf::from(
        "/tmp/missing.duckdb",
    ))));
    assert_eq!(
        flow2.next_puzzle(),
        Err(SolvePuzzlesError::DatabaseNotFound(PathBuf::from(
            "/tmp/missing.duckdb"
        )))
    );
    assert_eq!(
        flow2.state(),
        Some(&PuzzleState::Ended(EndReason::NotStarted))
    );

    // A replaced database file is read again on the next call.
    db2.set_next_error(None);
    db2.puzzles
        .lock()
        .unwrap()
        .push((standard("p2", "d2d4 d7d5", 1300), vec![]));
    let _ = flow2.next_puzzle().unwrap();
    flow2.close_database();
    db2.puzzles.lock().unwrap().remove(0);
    flow2
        .open_database(Path::new("/tmp/missing.duckdb"), 3)
        .unwrap();
    // The stored cursor of the larger old database now ends the shorter one.
    assert!(flow2.next_puzzle().unwrap().is_none());
    assert_eq!(
        flow2.state(),
        Some(&PuzzleState::Ended(EndReason::AllShown))
    );
    flow2.apply_filter(PuzzleFilter::default()).unwrap();
    assert_eq!(
        flow2.next_puzzle().unwrap().unwrap().id,
        PuzzleId::new("p2")
    );
}

#[test]
fn zero_matches_one_puzzle_replay_errors_and_storage_failures() {
    let items = vec![(standard("only", "e2e4 e7e5", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    open(&mut flow, &sessions, "/tmp/one.duckdb");
    assert!(flow.next_puzzle().unwrap().is_some());
    assert!(flow.next_puzzle().unwrap().is_none());
    assert_eq!(flow.state(), Some(&PuzzleState::Ended(EndReason::AllShown)));
    assert_eq!(flow.hint(), Err(SolvePuzzlesError::NotWaiting));
    assert_eq!(flow.submit_move("e7e5"), Err(SolvePuzzlesError::NotWaiting));
    assert_eq!(flow.replay(), Err(SolvePuzzlesError::NoPuzzle));

    // No matching puzzle lands in its own ended reason.
    flow.apply_filter(PuzzleFilter::new(RatingRange {
        min: Rating::new(2000),
        max: Rating::new(2100),
    }))
    .unwrap();
    assert!(flow.next_puzzle().unwrap().is_none());
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::NoMatchingPuzzles))
    );

    // A failing session write leaves the runtime state unchanged.
    flow.apply_filter(PuzzleFilter::default()).unwrap();
    let _ = flow.next_puzzle().unwrap();
    *sessions.fail_write.lock().unwrap() = true;
    assert!(matches!(
        flow.submit_move("e7e5"),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(flow.outcome_for(&PuzzleId::new("only")), None);
    *sessions.fail_write.lock().unwrap() = false;
    assert_eq!(
        flow.submit_move("e7e5"),
        Ok(MoveResult::Correct { finished: true })
    );
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("only")),
        Some(PuzzleOutcome::Solved)
    );
    flow.replay().unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("only")),
        Some(PuzzleOutcome::Solved)
    );

    // Read, quarantine and invalid-session errors are typed.
    let (mut failure_flow, _, failing_sessions) = setup(Vec::new());
    *failing_sessions.fail_read.lock().unwrap() = true;
    assert!(matches!(
        failure_flow.open_database(Path::new("/tmp/read.duckdb"), 1),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    *failing_sessions.fail_read.lock().unwrap() = false;
    failing_sessions.put(Path::new("/tmp/read.duckdb"), b"broken");
    *failing_sessions.fail_quarantine.lock().unwrap() = true;
    assert!(matches!(
        failure_flow.open_database(Path::new("/tmp/read.duckdb"), 1),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    *failing_sessions.fail_quarantine.lock().unwrap() = false;
    assert_eq!(
        failure_flow.next_puzzle(),
        Err(SolvePuzzlesError::NoDatabase)
    );
}

#[test]
fn invalid_puzzle_data_is_reported_without_changing_state() {
    let items = vec![(puzzle("bad", START_FEN, "e2e4 e7e4", 1200), vec![])];
    let (mut flow, db, sessions) = setup(items);
    open(&mut flow, &sessions, "/tmp/bad.duckdb");
    assert_eq!(flow.next_puzzle(), Err(SolvePuzzlesError::InvalidPuzzle));
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::NotStarted))
    );
    assert_eq!(flow.session().unwrap().cursor(), 0);
    // Database info accessors expose the loaded summary.
    assert_eq!(flow.database_info().unwrap().puzzle_count, 1);
    assert_eq!(flow.database(), Some(Path::new("/tmp/bad.duckdb")));
    let _ = db;
}

#[test]
fn session_round_trip_preserves_solved_failed_and_ended_states() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
        (standard("p3", "c2c4 c7c5", 1400), vec![]),
    ];
    let (mut flow, db, sessions) = setup(items);
    let path = Path::new("/tmp/round.duckdb");
    open(&mut flow, &sessions, "/tmp/round.duckdb");
    let _ = flow.next_puzzle().unwrap();
    flow.submit_move("e7e6").unwrap();
    let failed = sessions.get(path).unwrap();
    let mut restored = SolvePuzzles::new(db.clone(), sessions.clone());
    restored.open_database(path, 1).unwrap();
    assert!(matches!(restored.state(), Some(PuzzleState::Failed(_))));
    assert_eq!(
        restored.session().unwrap().filter(),
        flow.session().unwrap().filter()
    );

    let _ = flow.next_puzzle().unwrap();
    flow.submit_move("d7d5").unwrap();
    let solved = sessions.get(path).unwrap();
    assert_ne!(solved, failed);
    let mut restored = SolvePuzzles::new(db.clone(), sessions.clone());
    restored.open_database(path, 1).unwrap();
    assert!(matches!(restored.state(), Some(PuzzleState::Solved(_))));

    let _ = flow.next_puzzle().unwrap();
    assert!(flow.next_puzzle().unwrap().is_none());
    let ended = sessions.get(path).unwrap();
    assert!(String::from_utf8_lossy(&ended).contains("all_shown"));
    let mut restored = SolvePuzzles::new(db, sessions.clone());
    restored.open_database(path, 1).unwrap();
    assert_eq!(
        restored.state(),
        Some(&PuzzleState::Ended(EndReason::AllShown))
    );
    assert_eq!(
        restored.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Failed)
    );
    assert_eq!(
        restored.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Solved)
    );
    assert_eq!(restored.current(), None);
}

#[test]
fn two_sessions_on_one_database_keep_independent_state() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec![]),
        (standard("p2", "d2d4 d7d5", 1300), vec![]),
    ];
    let db = FakeDatabase::new(items);
    let sessions_a = Arc::new(FakeSessions::default());
    let sessions_b = Arc::new(FakeSessions::default());
    let mut a = SolvePuzzles::new(db.clone(), sessions_a);
    let mut b = SolvePuzzles::new(db, sessions_b);
    a.open_database(Path::new("/tmp/shared.duckdb"), 1).unwrap();
    b.open_database(Path::new("/tmp/shared.duckdb"), 2).unwrap();
    let _ = a.next_puzzle().unwrap();
    let _ = b.next_puzzle().unwrap();
    a.submit_move("e7e5").unwrap();
    assert_eq!(
        a.outcome_for(&PuzzleId::new("p1")),
        Some(PuzzleOutcome::Solved)
    );
    assert_eq!(b.outcome_for(&PuzzleId::new("p1")), None);
    assert!(matches!(b.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(
        b.submit_move("e7e5"),
        Ok(MoveResult::Correct { finished: true })
    );
}

#[test]
fn progressive_mode_raises_after_a_helped_solution_too() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1500), vec![]),
        (standard("p2", "d2d4 d7d5", 1500), vec![]),
    ];
    let (mut flow, _db, sessions) = setup(items);
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings).unwrap();
    open(&mut flow, &sessions, "/tmp/help.duckdb");
    let _ = flow.next_puzzle().unwrap();
    flow.hint().unwrap();
    flow.submit_move("e7e5").unwrap();
    let _ = flow.next_puzzle().unwrap();
    assert_eq!(flow.settings().range.min.value(), 1550);
    assert_eq!(flow.settings().range.max.value(), 1600);
}

#[test]
fn set_settings_resets_an_open_filter_and_reveal_after_failure_is_idempotent() {
    let items = vec![
        (standard("p1", "e2e4 e7e5", 1200), vec!["mate".into()]),
        (standard("p2", "d2d4 d7d5", 1600), vec!["endgame".into()]),
    ];
    let (mut flow, db, sessions) = setup(items);
    flow.set_settings(PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1100),
            max: Rating::new(1700),
        },
        ..PuzzleSettings::default()
    })
    .unwrap();
    open(&mut flow, &sessions, "/tmp/settings.duckdb");
    let _ = flow.next_puzzle().unwrap();
    let changed = PuzzleSettings {
        range: RatingRange {
            min: Rating::new(1500),
            max: Rating::new(1700),
        },
        themes: vec!["endgame".into()],
        progressive: false,
        hide_rating: false,
    };
    flow.set_settings(changed.clone()).unwrap();
    assert_eq!(
        flow.state(),
        Some(&PuzzleState::Ended(EndReason::FilterChanged))
    );
    assert_eq!(flow.settings(), &changed);
    let _ = flow.next_puzzle().unwrap();
    assert_eq!(flow.current().unwrap().id, PuzzleId::new("p2"));
    flow.submit_move("d7d6").unwrap();
    assert!(matches!(flow.state(), Some(PuzzleState::Failed(_))));
    flow.reveal_solution().unwrap();
    let revealed = flow.session().unwrap().state().attempt().unwrap();
    assert_eq!(revealed.hint(), HintStep::Solution);
    assert_eq!(revealed.played().len(), 2);
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("p2")),
        Some(PuzzleOutcome::Failed)
    );
    let queries = db.queries();
    assert_eq!(queries.last().unwrap().0, changed.filter());
}

#[test]
fn odd_solution_lines_finish_after_the_last_automatic_reply() {
    let items = vec![(standard("odd", "e2e4 e7e5 g1f3", 1200), vec![])];
    let (mut flow, _db, sessions) = setup(items);
    open(&mut flow, &sessions, "/tmp/odd.duckdb");
    let _ = flow.next_puzzle().unwrap();
    assert_eq!(
        flow.submit_move("e7e5"),
        Ok(MoveResult::Correct { finished: true })
    );
    let attempt = flow.session().unwrap().state().attempt().unwrap();
    assert_eq!(attempt.played().len(), 3);
    assert_eq!(
        flow.outcome_for(&PuzzleId::new("odd")),
        Some(PuzzleOutcome::Solved)
    );
}

#[test]
fn session_write_rules_and_restore_errors_are_checked() {
    let db = FakeDatabase::new(vec![(standard("p1", "e2e4 e7e5", 1200), vec![])]);
    let sessions = Arc::new(FakeSessions::default());
    let path = Path::new("/tmp/write-fail.duckdb");
    let mut flow = SolvePuzzles::new(db.clone(), sessions.clone());
    assert_eq!(flow.delete_database(), Err(SolvePuzzlesError::NoDatabase));
    open(&mut flow, &sessions, "/tmp/write-fail.duckdb");
    let _ = flow.next_puzzle().unwrap();
    *sessions.fail_write.lock().unwrap() = true;
    assert!(matches!(
        flow.hint(),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    assert!(matches!(
        flow.reveal_solution(),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    assert!(matches!(
        flow.replay(),
        Err(SolvePuzzlesError::SessionStorage(_))
    ));
    *sessions.fail_write.lock().unwrap() = false;
    let valid: serde_json::Value = serde_json::from_slice(&sessions.get(path).unwrap()).unwrap();
    // A stored waiting state with an even number of played moves is corrupt.
    let mut bad_waiting = valid.clone();
    bad_waiting["state"]["played"] = serde_json::json!(["e2e4", "e7e5"]);
    sessions.put(path, &serde_json::to_vec(&bad_waiting).unwrap());
    let mut broken = SolvePuzzles::new(db.clone(), sessions.clone());
    broken.open_database(path, 1).unwrap();
    assert!(matches!(
        broken.notice(),
        Some(SessionNotice::UnreadableFile { .. })
    ));
    // A stored session whose first move differs from the puzzle line is corrupt.
    let mut mismatch = valid;
    mismatch["state"]["played"] = serde_json::json!(["d2d4"]);
    sessions.put(path, &serde_json::to_vec(&mismatch).unwrap());
    let mut broken_again = SolvePuzzles::new(db, sessions);
    broken_again.open_database(path, 1).unwrap();
    assert!(matches!(
        broken_again.notice(),
        Some(SessionNotice::UnreadableFile { .. })
    ));
}

#[test]
fn filters_and_settings_can_be_updated_before_a_database_is_open() {
    let db = FakeDatabase::new(Vec::new());
    let sessions = Arc::new(FakeSessions::default());
    let mut flow = SolvePuzzles::new(db, sessions);
    let filter = PuzzleFilter::new(RatingRange {
        min: Rating::new(1300),
        max: Rating::new(1400),
    })
    .with_themes(vec!["mate".into()]);
    flow.apply_filter(filter.clone()).unwrap();
    assert_eq!(flow.settings().filter(), filter);
    assert_eq!(flow.next_puzzle(), Err(SolvePuzzlesError::NoDatabase));
    let mut settings = PuzzleSettings::default();
    settings.progressive = true;
    flow.set_settings(settings).unwrap();
    assert!(flow.settings().progressive);
    let invalid = PuzzleSettings {
        themes: vec!["".into()],
        ..PuzzleSettings::default()
    };
    assert_eq!(
        flow.set_settings(invalid),
        Err(SolvePuzzlesError::InvalidSettings)
    );
    let _ = flow.session().map(|session| session.results().len());
    let id = PuzzleId::new("x");
    assert!(id.as_str().contains('x'));
    assert_eq!(id.to_string(), "x");
}
