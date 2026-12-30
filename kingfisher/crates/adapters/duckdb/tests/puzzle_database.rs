//! Integration tests for the puzzle database reader and importer.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cognitive_complexity,
    reason = "integration tests build database fixtures and check whole flows"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use duckdb::{Connection, params};
use kingfisher_app::import_puzzles::{ImportJob, ImportPuzzlesPort, ImportRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{
    MoveResult, NextPuzzleAnswer, NextPuzzleQuery, PuzzleDatabaseHandle, PuzzleDatabasePort,
    PuzzleFilter, PuzzleId, PuzzleOutcome, PuzzleSessionPort, PuzzleState, Rating, RatingRange,
    SolvePuzzles, SolvePuzzlesError,
};
use kingfisher_duckdb::import_puzzles::DuckDbPuzzleImporter;
use kingfisher_duckdb::solve_puzzles::DuckDbPuzzleDatabase;
use tempfile::tempdir;

const HEADER: &str =
    "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags";
const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn row(id: &str, rating: u16, themes: &str) -> String {
    let escaped = themes.replace('"', "\"\"");
    format!("{id},{START},e2e4 e7e5,{rating},50,80,100,\"{escaped}\",https://example.org,opening")
}

fn write_csv(dir: &Path, rows: &[String]) -> PathBuf {
    let path = dir.join("puzzles.csv");
    let mut text = format!("{HEADER}\n");
    for item in rows {
        text.push_str(item);
        text.push('\n');
    }
    fs::write(&path, text).unwrap();
    path
}

fn import_csv(source: &Path, target: &Path) {
    let request = ImportRequest {
        source: source.to_path_buf(),
        target: target.to_path_buf(),
    };
    let mut on_event = |_| {};
    DuckDbPuzzleImporter::new()
        .import_puzzles(ImportJob {
            request: &request,
            cancel: &Cancel::new(),
            on_event: &mut on_event,
        })
        .unwrap();
}

fn filter(min: u16, max: u16, themes: &[&str]) -> PuzzleFilter {
    PuzzleFilter {
        range: RatingRange {
            min: Rating::new(min),
            max: Rating::new(max),
        },
        themes: themes.iter().map(|theme| theme.to_string()).collect(),
    }
}

fn query(
    handle: &Arc<dyn PuzzleDatabaseHandle>,
    filter: &PuzzleFilter,
    seed: u64,
    cursor: u64,
) -> NextPuzzleAnswer {
    handle
        .next_puzzle(
            NextPuzzleQuery {
                filter,
                seed,
                cursor,
                exclude: &BTreeSet::new(),
            },
            &Cancel::new(),
        )
        .unwrap()
}

fn next(
    handle: &Arc<dyn PuzzleDatabaseHandle>,
    filter: &PuzzleFilter,
    seed: u64,
    cursor: u64,
) -> Option<(PuzzleId, u64)> {
    match query(handle, filter, seed, cursor) {
        NextPuzzleAnswer::Puzzle(next) => Some((next.puzzle.id, next.next_cursor)),
        NextPuzzleAnswer::Exhausted { .. } => None,
    }
}

#[test]
fn info_and_next_cover_matches_without_repeats_in_a_seeded_order() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("puzzles.duckdb");
    let mut rows = Vec::new();
    for index in 0..60_u16 {
        let rating = 1000 + index * 20;
        let themes = if index % 2 == 0 {
            "alpha beta"
        } else {
            "alpha gamma"
        };
        rows.push(row(&format!("p{index}"), rating, themes));
    }
    let source = write_csv(dir.path(), &rows);
    import_csv(&source, &db);
    let port = DuckDbPuzzleDatabase::new();
    let opened = port.open(&db, &Cancel::new()).unwrap();
    let info = opened.info;
    assert_eq!(info.puzzle_count, 60);
    let range = info.rating_range.unwrap();
    assert_eq!(range.min.value(), 1000);
    assert_eq!(range.max.value(), 2180);
    assert_eq!(info.themes.len(), 3);
    let beta = info
        .themes
        .iter()
        .find(|theme| theme.name == "beta")
        .unwrap();
    assert_eq!(beta.count, 30);

    let chosen = filter(1100, 1500, &["alpha"]);
    let mut seen = BTreeSet::new();
    let mut cursor = 0;
    while let Some((id, next_cursor)) = next(&opened.handle, &chosen, 42, cursor) {
        assert!(seen.insert(id.clone()), "repeated {id}");
        cursor = next_cursor;
    }
    assert_eq!(seen.len(), 21);
    let exhausted = query(&opened.handle, &chosen, 42, cursor);
    assert_eq!(exhausted, NextPuzzleAnswer::Exhausted { match_count: 21 });

    let order = |seed: u64| {
        let mut out = Vec::new();
        let mut cursor = 0;
        while let Some((id, next_cursor)) = next(&opened.handle, &chosen, seed, cursor) {
            out.push(id);
            cursor = next_cursor;
        }
        out
    };
    let first = order(42);
    assert_eq!(first, order(42));
    let other = order(99);
    assert_ne!(first, other);
    assert_eq!(first.len(), 21);
}

#[test]
fn all_theme_intersection_and_unusual_theme_names_are_safe() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("themes.duckdb");
    let unusual = "x');DROP_TABLE_themes;--";
    let json_theme = "{\"$gt\":\"\"}";
    let rows = vec![
        row("a", 1200, "alpha beta"),
        row("b", 1200, "alpha"),
        row("c", 1200, unusual),
        row("d", 1200, json_theme),
    ];
    let source = write_csv(dir.path(), &rows);
    import_csv(&source, &db);
    let port = DuckDbPuzzleDatabase::new();
    let opened = port.open(&db, &Cancel::new()).unwrap();
    let both = filter(1000, 1400, &["alpha", "beta"]);
    let first = next(&opened.handle, &both, 1, 0).unwrap();
    assert_eq!(first.0, PuzzleId::new("a"));
    assert!(next(&opened.handle, &both, 1, first.1).is_none());
    let weird = filter(1000, 1400, &[unusual]);
    assert_eq!(
        next(&opened.handle, &weird, 7, 0).unwrap().0,
        PuzzleId::new("c")
    );
    let json = filter(1000, 1400, &[json_theme]);
    assert_eq!(
        next(&opened.handle, &json, 7, 0).unwrap().0,
        PuzzleId::new("d")
    );
    let missing = filter(1000, 1400, &["does-not-exist' OR '1'='1"]);
    assert_eq!(
        query(&opened.handle, &missing, 7, 0),
        NextPuzzleAnswer::Exhausted { match_count: 0 }
    );
    assert_eq!(opened.info.themes.len(), 4);
}

#[test]
fn single_puzzle_zero_matches_and_ended_cursor_behave() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("one.duckdb");
    let source = write_csv(dir.path(), &[row("only", 1500, "mate")]);
    import_csv(&source, &db);
    let port = DuckDbPuzzleDatabase::new();
    let opened = port.open(&db, &Cancel::new()).unwrap();
    let matching = filter(1400, 1600, &[]);
    let first = next(&opened.handle, &matching, 5, 0).unwrap();
    assert_eq!(first.0, PuzzleId::new("only"));
    assert_eq!(
        query(&opened.handle, &matching, 5, first.1),
        NextPuzzleAnswer::Exhausted { match_count: 1 }
    );
    let impossible = filter(3000, 3100, &[]);
    assert_eq!(
        query(&opened.handle, &impossible, 5, 0),
        NextPuzzleAnswer::Exhausted { match_count: 0 }
    );
    assert!(next(&opened.handle, &matching, 5, 100).is_none());
}

#[test]
fn switching_filters_rebuilds_the_single_match_list() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("switch.duckdb");
    let mut rows = Vec::new();
    for index in 0..12_u16 {
        rows.push(row(&format!("c{index}"), 1000 + index * 10, "mate"));
    }
    let source = write_csv(dir.path(), &rows);
    import_csv(&source, &db);
    let port = DuckDbPuzzleDatabase::new();
    let opened = port.open(&db, &Cancel::new()).unwrap();
    for index in 0..10_u16 {
        let rating = 1000 + index * 10;
        let exact = filter(rating, rating, &["mate"]);
        assert_eq!(
            next(&opened.handle, &exact, index as u64, 0).unwrap().0,
            PuzzleId::new(format!("c{index}"))
        );
    }
    let range = filter(1000, 1050, &[]);
    let mut seen = BTreeSet::new();
    let mut cursor = 0;
    while let Some((id, next_cursor)) = next(&opened.handle, &range, 1, cursor) {
        assert!(seen.insert(id));
        cursor = next_cursor;
    }
    assert_eq!(seen.len(), 6);
}

#[test]
fn deleting_a_database_removes_it_and_missing_is_not_an_error() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("delete.duckdb");
    let source = write_csv(dir.path(), &[row("one", 1500, "")]);
    import_csv(&source, &db);
    let port = DuckDbPuzzleDatabase::new();
    let opened = port.open(&db, &Cancel::new()).unwrap();
    drop(opened);
    port.delete_database(&db).unwrap();
    assert!(!db.exists());
    port.delete_database(&db).unwrap();
    assert!(matches!(
        port.open(&db, &Cancel::new()).err(),
        Some(SolvePuzzlesError::DatabaseNotFound(_))
    ));
}

fn create_legacy_db(path: &Path) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE puzzles (
                id INTEGER PRIMARY KEY, fen VARCHAR NOT NULL, moves VARCHAR NOT NULL,
                rating INTEGER NOT NULL, rating_deviation INTEGER NOT NULL,
                popularity INTEGER NOT NULL, nb_plays INTEGER NOT NULL
            );
            CREATE TABLE themes (id INTEGER PRIMARY KEY, name VARCHAR NOT NULL UNIQUE);
            CREATE TABLE puzzle_themes (
                puzzle_id INTEGER NOT NULL, theme_id INTEGER NOT NULL,
                PRIMARY KEY (puzzle_id, theme_id)
            );
            INSERT INTO themes VALUES (1, 'opening'), (2, 'endgame'), (3, 'mate');
            INSERT INTO puzzles VALUES
                (1, 'rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1', 'e2e4 e7e5', 1200, 60, 90, 100),
                (2, 'rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1', 'd2d4 d7d5', 1600, 61, 91, 101),
                (3, 'rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1', 'f2f3 e7e5 g2g4 d8h4', 1800, 62, 92, 102);
            INSERT INTO puzzle_themes VALUES (1, 1), (2, 2), (3, 3);
            CHECKPOINT;",
        )
        .unwrap();
}

#[test]
fn legacy_databases_open_read_only_without_changing_bytes() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("legacy.duckdb");
    create_legacy_db(&db);
    let before = fs::read(&db).unwrap();
    let names_before = fs::read_dir(dir.path()).unwrap().count();
    let port = DuckDbPuzzleDatabase::new();
    let opened = port.open(&db, &Cancel::new()).unwrap();
    assert_eq!(opened.info.puzzle_count, 3);
    assert_eq!(opened.info.rating_range.unwrap().min.value(), 1200);
    assert_eq!(opened.info.rating_range.unwrap().max.value(), 1800);
    assert_eq!(
        opened
            .info
            .themes
            .iter()
            .map(|theme| theme.name.as_str())
            .collect::<Vec<_>>(),
        vec!["endgame", "mate", "opening"]
    );
    let chosen = filter(1500, 1700, &["endgame"]);
    let first = next(&opened.handle, &chosen, 11, 0).unwrap();
    assert_eq!(first.0, PuzzleId::new("2"));
    assert!(next(&opened.handle, &chosen, 11, first.1).is_none());
    let opening = filter(1000, 1300, &["opening"]);
    assert_eq!(
        next(&opened.handle, &opening, 11, 0).unwrap().0,
        PuzzleId::new("1")
    );
    let any = filter(1000, 2000, &["endgame", "opening"]);
    assert_eq!(
        query(&opened.handle, &any, 1, 0),
        NextPuzzleAnswer::Exhausted { match_count: 0 }
    );
    drop(opened);
    assert_eq!(fs::read(&db).unwrap(), before);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), names_before);
}

#[test]
fn legacy_database_without_themes_table_still_serves_puzzle_queries() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("minimal.duckdb");
    {
        let connection = Connection::open(&db).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE puzzles (
                    id INTEGER PRIMARY KEY, fen VARCHAR NOT NULL, moves VARCHAR NOT NULL,
                    rating INTEGER NOT NULL, rating_deviation INTEGER NOT NULL,
                    popularity INTEGER NOT NULL, nb_plays INTEGER NOT NULL
                );
                INSERT INTO puzzles VALUES (1, 'fen', 'moves', 1500, 50, 10, 20);
                CHECKPOINT;",
            )
            .unwrap();
    }
    let port = DuckDbPuzzleDatabase::new();
    let opened = port.open(&db, &Cancel::new()).unwrap();
    assert_eq!(opened.info.puzzle_count, 1);
    assert!(opened.info.themes.is_empty());
    let any = filter(1000, 2000, &[]);
    assert_eq!(
        next(&opened.handle, &any, 1, 0).unwrap().0,
        PuzzleId::new("1")
    );
    let themed = filter(1000, 2000, &["endgame"]);
    assert!(next(&opened.handle, &themed, 1, 0).is_none());
}

#[test]
fn sqlite_other_files_and_newer_formats_are_rejected_without_changes() {
    let dir = tempdir().unwrap();
    let port = DuckDbPuzzleDatabase::new();
    let sqlite = dir.path().join("legacy.db3");
    fs::write(&sqlite, b"SQLite format 3\0 legacy puzzle data").unwrap();
    assert!(matches!(
        port.open(&sqlite, &Cancel::new()),
        Err(SolvePuzzlesError::LegacyDatabase(_))
    ));
    assert_eq!(
        fs::read(&sqlite).unwrap(),
        b"SQLite format 3\0 legacy puzzle data"
    );

    let text = dir.path().join("text.duckdb");
    fs::write(&text, b"not a duckdb database file at all").unwrap();
    assert!(matches!(
        port.open(&text, &Cancel::new()),
        Err(SolvePuzzlesError::NotADatabase(_))
    ));
    assert_eq!(
        fs::read(&text).unwrap(),
        b"not a duckdb database file at all"
    );

    let newer = dir.path().join("newer.duckdb");
    {
        let connection = Connection::open(&newer).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
                 INSERT INTO db_info VALUES ('format_version', '2'), ('kind', 'puzzles');
                 CREATE TABLE puzzles (id INTEGER);
                 CHECKPOINT;",
            )
            .unwrap();
    }
    let before = fs::read(&newer).unwrap();
    assert_eq!(
        port.open(&newer, &Cancel::new()).err(),
        Some(SolvePuzzlesError::NewerDatabase { version: 2 })
    );
    assert_eq!(fs::read(&newer).unwrap(), before);

    let game = dir.path().join("games.duckdb");
    {
        let connection = Connection::open(&game).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
                 INSERT INTO db_info VALUES ('format_version', '1'), ('kind', 'games');
                 CHECKPOINT;",
            )
            .unwrap();
    }
    assert!(matches!(
        port.open(&game, &Cancel::new()),
        Err(SolvePuzzlesError::NotADatabase(_))
    ));
}

#[test]
fn replacing_or_deleting_a_database_is_seen_by_an_open_handle() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("swap.duckdb");
    let first = write_csv(dir.path(), &[row("old", 1200, "")]);
    import_csv(&first, &db);
    let port = DuckDbPuzzleDatabase::new();
    let opened = port.open(&db, &Cancel::new()).unwrap();
    let any = filter(1000, 2000, &[]);
    assert_eq!(
        next(&opened.handle, &any, 1, 0).unwrap().0,
        PuzzleId::new("old")
    );
    fs::remove_file(&db).unwrap();
    assert!(matches!(
        opened.handle.next_puzzle(
            NextPuzzleQuery {
                filter: &any,
                seed: 1,
                cursor: 0,
                exclude: &BTreeSet::new(),
            },
            &Cancel::new()
        ),
        Err(SolvePuzzlesError::DatabaseNotFound(_))
    ));
    let second_dir = tempdir().unwrap();
    let second = write_csv(second_dir.path(), &[row("new", 1800, "")]);
    import_csv(&second, &db);
    assert_eq!(
        next(&opened.handle, &any, 1, 0).unwrap().0,
        PuzzleId::new("new")
    );
    drop(opened);
    let _connection = Connection::open(&db).unwrap();
}

fn create_modern_database(path: &Path, rows: u32) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
             INSERT INTO db_info VALUES
                ('format_version', '1'), ('kind', 'puzzles'),
                ('puzzle_count', '0'), ('min_rating', '0'), ('max_rating', '0');
             CREATE TABLE puzzles (
                id UINTEGER NOT NULL, puzzle_key VARCHAR NOT NULL, fen VARCHAR NOT NULL,
                moves VARCHAR NOT NULL, rating USMALLINT NOT NULL,
                rating_deviation USMALLINT NOT NULL, popularity INTEGER NOT NULL,
                nb_plays UINTEGER NOT NULL, theme0 UBIGINT NOT NULL, theme1 UBIGINT NOT NULL,
                theme2 UBIGINT NOT NULL, theme3 UBIGINT NOT NULL
             );
             CREATE TABLE themes (id UINTEGER NOT NULL, name VARCHAR NOT NULL, puzzle_count UINTEGER NOT NULL);",
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO puzzles
             SELECT i::UINTEGER, 'p' || i, 'fen', 'moves',
                    (CASE WHEN i % 2 <> 0 THEN 2000
                          WHEN i % 4 = 0 THEN 1200
                          ELSE 1210 END)::USMALLINT,
                    50::USMALLINT, 80::INTEGER, 100::UINTEGER,
                    1::UBIGINT, 0::UBIGINT, 0::UBIGINT, 0::UBIGINT
             FROM range(?) t(i);",
            params![rows],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE db_info SET value = ? WHERE name = 'puzzle_count';",
            params![rows.to_string()],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO themes VALUES (0, 'mate', ?);",
            params![rows / 2 + 1],
        )
        .unwrap();
    connection.execute_batch("CHECKPOINT;").unwrap();
}

#[test]
fn a_large_match_list_returns_distinct_matches_and_exhausts_cleanly() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("large.duckdb");
    create_modern_database(&db, 200_001);
    let port = DuckDbPuzzleDatabase::new();
    let opened = port.open(&db, &Cancel::new()).unwrap();
    let broad = filter(1000, 1500, &[]);
    let mut seen = BTreeSet::new();
    let mut cursor = 0;
    for _ in 0..5 {
        let found = next(&opened.handle, &broad, 17, cursor).unwrap();
        assert!(seen.insert(found.0.clone()));
        cursor = found.1;
    }
    assert!(next(&opened.handle, &broad, 17, 100_001).is_none());
    assert_eq!(
        query(&opened.handle, &broad, 17, 100_001),
        NextPuzzleAnswer::Exhausted {
            match_count: 100_001
        }
    );
    let narrow = filter(1200, 1200, &[]);
    let first = next(&opened.handle, &narrow, 3, 0).unwrap();
    let second = next(&opened.handle, &narrow, 3, first.1).unwrap();
    assert_ne!(first.0, second.0);
    assert!(matches!(
        opened.handle.next_puzzle(
            NextPuzzleQuery {
                filter: &broad,
                seed: 1,
                cursor: 0,
                exclude: &BTreeSet::new(),
            },
            &{
                let c = Cancel::new();
                c.cancel();
                c
            }
        ),
        Err(SolvePuzzlesError::Cancelled)
    ));
}

#[test]
fn malformed_format_marker_and_metadata_are_reported_cleanly() {
    let dir = tempdir().unwrap();
    let port = DuckDbPuzzleDatabase::new();
    let invalid_version = dir.path().join("bad-version.duckdb");
    {
        let connection = Connection::open(&invalid_version).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
                 INSERT INTO db_info VALUES ('format_version', 'not-a-number'), ('kind', 'puzzles');
                 CREATE TABLE puzzles (id INTEGER);
                 CHECKPOINT;",
            )
            .unwrap();
    }
    assert!(matches!(
        port.open(&invalid_version, &Cancel::new()),
        Err(SolvePuzzlesError::NotADatabase(_))
    ));
    let missing_count = dir.path().join("missing-count.duckdb");
    {
        let connection = Connection::open(&missing_count).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
                 INSERT INTO db_info VALUES ('format_version', '1'), ('kind', 'puzzles');
                 CREATE TABLE puzzles (id INTEGER);
                 CREATE TABLE themes (id UINTEGER, name VARCHAR, puzzle_count UINTEGER);
                 CHECKPOINT;",
            )
            .unwrap();
    }
    assert!(matches!(
        port.open(&missing_count, &Cancel::new()),
        Err(SolvePuzzlesError::DatabaseFailed(_))
    ));
    let empty = dir.path().join("empty.duckdb");
    fs::write(&empty, "").unwrap();
    assert!(matches!(
        port.open(&empty, &Cancel::new()),
        Err(SolvePuzzlesError::NotADatabase(_))
    ));
    let folder = dir.path().join("folder.duckdb");
    fs::create_dir(&folder).unwrap();
    assert!(matches!(
        port.open(&folder, &Cancel::new()),
        Err(SolvePuzzlesError::NotADatabase(_))
    ));
}

#[derive(Default)]
struct MemorySession {
    files: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
}

impl PuzzleSessionPort for MemorySession {
    fn read_session(&self, database: &Path) -> Result<Option<Vec<u8>>, SolvePuzzlesError> {
        Ok(self.files.lock().unwrap().get(database).cloned())
    }

    fn quarantine_session(&self, database: &Path) -> Result<PathBuf, SolvePuzzlesError> {
        self.files.lock().unwrap().remove(database);
        Ok(PathBuf::from(format!("{}.backup", database.display())))
    }

    fn write_session(&self, database: &Path, bytes: &[u8]) -> Result<(), SolvePuzzlesError> {
        self.files
            .lock()
            .unwrap()
            .insert(database.to_path_buf(), bytes.to_vec());
        Ok(())
    }

    fn delete_session(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
        self.files.lock().unwrap().remove(database);
        Ok(())
    }
}

#[test]
fn flow_solves_survives_restart_and_handles_deleted_or_replaced_database() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("flow.duckdb");
    let source = write_csv(
        dir.path(),
        &[row("p1", 1250, "mate"), row("p2", 1350, "endgame")],
    );
    import_csv(&source, &db);
    let sessions = Arc::new(MemorySession::default());
    let mut flow = SolvePuzzles::new(Arc::new(DuckDbPuzzleDatabase::new()), sessions.clone());
    let open = flow.request_open(&db, 42);
    flow.apply_open_result(open.run(&Cancel::new())).unwrap();
    let first = flow.request_next().unwrap().run(&Cancel::new());
    flow.apply_next_result(first, Duration::ZERO).unwrap();
    let first_id = flow.current().unwrap().id.clone();
    assert!(matches!(flow.state(), Some(PuzzleState::Waiting(_))));
    assert_eq!(
        flow.submit_move("e7e5", Duration::from_millis(10)).unwrap(),
        MoveResult::Correct { finished: true }
    );
    assert_eq!(flow.outcome_for(&first_id), Some(PuzzleOutcome::Solved));
    let flush = flow.take_flush_request().unwrap().unwrap();
    let written = flush.run();
    flow.take_session_write_result(written).unwrap();
    assert!(sessions.read_session(&db).unwrap().is_some());

    let mut restored = SolvePuzzles::new(Arc::new(DuckDbPuzzleDatabase::new()), sessions.clone());
    let open = restored.request_open(&db, 99);
    restored
        .apply_open_result(open.run(&Cancel::new()))
        .unwrap();
    assert_eq!(restored.current().unwrap().id, first_id);
    assert_eq!(restored.outcome_for(&first_id), Some(PuzzleOutcome::Solved));

    fs::remove_file(&db).unwrap();
    let request = restored.request_next().unwrap();
    let result = request.run(&Cancel::new());
    assert!(matches!(
        restored.apply_next_result(result, Duration::ZERO),
        Err(SolvePuzzlesError::DatabaseNotFound(_))
    ));
    let other_dir = tempdir().unwrap();
    let replacement = write_csv(other_dir.path(), &[row("new", 1400, "endgame")]);
    import_csv(&replacement, &db);
    restored
        .apply_filter(PuzzleFilter::default(), Duration::ZERO)
        .unwrap();
    let request = restored.request_next().unwrap();
    let result = request.run(&Cancel::new());
    restored.apply_next_result(result, Duration::ZERO).unwrap();
    assert_eq!(restored.current().unwrap().id, PuzzleId::new("new"));
    let delete = restored.request_delete().unwrap();
    restored
        .apply_delete_result(delete.run(&Cancel::new()))
        .unwrap();
    assert!(!db.exists());
    assert!(sessions.read_session(&db).unwrap().is_none());
}

#[test]
fn two_concurrent_handles_see_independent_seeded_orders() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("parallel.duckdb");
    let mut rows = Vec::new();
    for index in 0..40 {
        rows.push(row(&format!("p{index}"), 1200 + index as u16 * 10, "mate"));
    }
    let source = write_csv(dir.path(), &rows);
    import_csv(&source, &db);
    let mut handles = Vec::new();
    for seed in [1_u64, 2] {
        let db = db.clone();
        handles.push(std::thread::spawn(move || {
            let port = DuckDbPuzzleDatabase::new();
            let opened = port.open(&db, &Cancel::new()).unwrap();
            let filter = filter(1100, 1600, &["mate"]);
            let mut cursor = 0;
            let mut ids = Vec::new();
            for _ in 0..10 {
                let (id, next_cursor) = next(&opened.handle, &filter, seed, cursor).unwrap();
                ids.push(id);
                cursor = next_cursor;
            }
            ids
        }));
    }
    let first = handles.remove(0).join().unwrap();
    let second = handles.remove(0).join().unwrap();
    assert_eq!(first.len(), 10);
    assert_eq!(second.len(), 10);
    assert_ne!(first, second);
    assert_eq!(first.iter().collect::<BTreeSet<_>>().len(), 10);
    assert_eq!(second.iter().collect::<BTreeSet<_>>().len(), 10);
}
