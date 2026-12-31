//! Deleting games and cleaning up databases that were filled by importing.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration tests set up fixtures with assertions"
)]

use std::fs;
use std::path::{Path, PathBuf};

use duckdb::Connection;
use kingfisher_app::clean_database::{CleanDatabaseError, CleanDatabasePort};
use kingfisher_app::create_database::{CreateDatabasePort, CreateDatabaseRequest};
use kingfisher_app::import_games::{ImportGamesPort, ImportJob, ImportRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_duckdb::clean_database::DuckDbCleaner;
use kingfisher_duckdb::create_database::DuckDbCreator;
use kingfisher_duckdb::import_games::DuckDbImporter;
use tempfile::{TempDir, tempdir};

/// Empty games, but only the first has nothing at all in it.
const EMPTY: &str = "[White \"Nobody\"]\n\n*\n\n\
    [White \"Comment\"]\n\n{A plan} *\n\n\
    [White \"Position\"]\n[SetUp \"1\"]\n[FEN \"4k3/8/8/8/8/8/8/4K2R w K - 0 1\"]\n\n*\n\n";

fn many_games(count: usize) -> String {
    let game = |index| format!("[White \"Player {index}\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 *\n\n");
    (0..count).map(game).collect()
}

fn import(database: &Path, pgn: &str) {
    let source = database.with_extension("pgn");
    fs::write(&source, pgn).expect("test database");
    let request = ImportRequest {
        database: database.to_path_buf(),
        sources: vec![source.clone()],
    };
    let job = ImportJob {
        request: &request,
        cancel: &Cancel::new(),
        on_event: &mut |_| {},
    };
    DuckDbImporter::new()
        .import_games(job)
        .expect("test database");
    fs::remove_file(source).expect("test database");
}

fn database(name: &str, pgn: &str) -> (TempDir, PathBuf) {
    let folder = tempdir().expect("test database");
    let request = CreateDatabaseRequest {
        target: folder.path().join(name),
        title: "Mine".into(),
        description: "My games".into(),
    };
    let created = DuckDbCreator::new().create_database(&request, &Cancel::new());
    let path = created.expect("test database").path;
    import(&path, pgn);
    (folder, path)
}

fn texts(path: &Path, sql: &str) -> Vec<String> {
    let connection = Connection::open(path).expect("test database");
    let mut statement = connection.prepare(sql).expect("test database");
    let rows = statement
        .query_map([], |row| row.get(0))
        .expect("test database");
    rows.map(|row| row.expect("row")).collect()
}

fn whites(path: &Path) -> Vec<String> {
    texts(path, "SELECT white FROM games ORDER BY id;")
}

/// All rows of all tables, in the order they are stored.
fn content(path: &Path) -> [Vec<String>; 3] {
    [
        texts(
            path,
            "SELECT name || '=' || value FROM db_info ORDER BY name;",
        ),
        texts(path, "SELECT CAST(g AS VARCHAR) FROM games g;"),
        texts(path, "SELECT CAST(p AS VARCHAR) FROM positions p;"),
    ]
}

fn names(folder: &TempDir) -> Vec<String> {
    let entries = fs::read_dir(folder.path()).expect("test database");
    entries
        .map(|entry| {
            entry
                .expect("test database")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn deleted_games_take_their_positions_along_and_their_numbers_stay_unused() {
    let (_folder, path) = database("mine.duckdb", &many_games(3));
    assert_eq!(DuckDbCleaner.delete_games(&path, &[]), Ok(0));
    assert_eq!(DuckDbCleaner.delete_games(&path, &[2, 3, 99]), Ok(2));
    assert_eq!(whites(&path), ["Player 0"]);
    let games = "SELECT DISTINCT CAST(game_id AS VARCHAR) FROM positions;";
    assert_eq!(texts(&path, games), ["1"]);
    import(&path, "[White \"New\"]\n\n1. d4 *\n");
    let ids = texts(&path, "SELECT CAST(id AS VARCHAR) FROM games ORDER BY id;");
    assert_eq!(ids, ["1", "4"]);
    // A deleted game can come back.
    import(&path, &many_games(3));
    assert_eq!(whites(&path).len(), 4);
}

#[test]
fn cleaning_up_deletes_only_games_without_any_content() {
    let (folder, path) = database("o'mine \"1\".duckdb", &format!("{EMPTY}{}", many_games(2)));
    let report = DuckDbCleaner.clean_up(&path, &Cancel::new()).unwrap();
    assert_eq!(report.empty_games, 1);
    assert_eq!(
        whites(&path),
        ["Comment", "Position", "Player 0", "Player 1"]
    );
    assert_eq!(names(&folder), ["o'mine \"1\".duckdb"]);
}

#[test]
fn the_file_becomes_smaller_and_keeps_everything_else() {
    let (_folder, path) = database("mine.duckdb", &many_games(30_000));
    let most: Vec<u64> = (1..29_900).collect();
    DuckDbCleaner.delete_games(&path, &most).unwrap();
    let before = content(&path);
    let report = DuckDbCleaner.clean_up(&path, &Cancel::new()).unwrap();
    assert!(report.bytes_after < report.bytes_before, "{report:?}");
    assert_eq!(report.bytes_after, fs::metadata(&path).unwrap().len());
    assert_eq!(content(&path), before);
    // The new file works like any other.
    import(&path, "[White \"New\"]\n\n1. d4 *\n");
    assert_eq!(whites(&path).len(), 102);
}

#[test]
fn a_cancelled_cleaning_keeps_the_database_and_leaves_nothing_behind() {
    let (folder, path) = database("mine.duckdb", &many_games(30_000));
    let before = content(&path);
    let cancelled = Cancel::new();
    cancelled.cancel();
    let result = DuckDbCleaner.clean_up(&path, &cancelled);
    assert_eq!(result, Err(CleanDatabaseError::Cancelled));
    let late = Cancel::new();
    let result = std::thread::scope(|scope| {
        let work = scope.spawn(|| DuckDbCleaner.clean_up(&path, &late));
        while names(&folder).len() < 2 {
            std::thread::yield_now();
        }
        late.cancel();
        work.join().unwrap()
    });
    assert_eq!(result, Err(CleanDatabaseError::Cancelled));
    assert_eq!(content(&path), before);
    assert_eq!(names(&folder), ["mine.duckdb"]);
}

#[test]
fn cleaning_up_completes_an_index_that_an_import_left_behind() {
    let (_folder, path) = database("mine.duckdb", &many_games(3));
    let before = content(&path);
    let connection = duckdb::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "DELETE FROM positions WHERE game_id > 1;
             UPDATE db_info SET value = '1' WHERE name = 'positions_through_game';",
        )
        .unwrap();
    connection.close().unwrap();
    let rows = |[info, games, mut positions]: [Vec<String>; 3]| {
        positions.sort();
        [info, games, positions]
    };
    let before = rows(before);
    assert_ne!(rows(content(&path)), before);
    DuckDbCleaner.clean_up(&path, &Cancel::new()).unwrap();
    assert_eq!(rows(content(&path)), before);
}
