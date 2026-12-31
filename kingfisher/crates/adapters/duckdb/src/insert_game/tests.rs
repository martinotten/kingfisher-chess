use std::fs;
use std::path::{Path, PathBuf};

use duckdb::Connection;
use kingfisher_app::insert_game::{InsertGameError, InsertGamePort, InsertGameRequest};
use tempfile::{TempDir, tempdir};

use super::DuckDbInserter;
use crate::open_database::lock_database::hold_in_child_process;
use crate::open_database::store_schema;

const SCHOLAR: &str = "[White \"Ada\"]\n[Black \"Ben\"]\n\n1. e4 e5 2. Qh5 Nc6 *";
const LONDON: &str = "[White \"Cleo\"]\n[Black \"Dan\"]\n\n1. d4 d5 2. Bf4 *";

fn database() -> (TempDir, PathBuf) {
    let folder = tempdir().unwrap();
    let path = folder.path().join("mine.duckdb");
    let connection = Connection::open(&path).unwrap();
    store_schema::create_schema(&connection, "Mine", "").unwrap();
    connection.close().unwrap();
    (folder, path)
}

fn write(path: &Path, pgn: &str, replaces: Option<u64>) -> Result<u64, InsertGameError> {
    DuckDbInserter.insert_game(&InsertGameRequest {
        database: path.to_path_buf(),
        replaces,
        pgn: pgn.to_owned(),
    })
}

/// Number, white player and count of positions of every game, in stored order.
fn games(path: &Path) -> Vec<(u32, String, u32)> {
    let connection = Connection::open(path).unwrap();
    let mut statement = connection
        .prepare(
            "SELECT id, white, (SELECT COUNT(*) FROM positions WHERE game_id = id)::UINTEGER
             FROM games ORDER BY games.rowid;",
        )
        .unwrap();
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)));
    rows.unwrap().map(Result::unwrap).collect()
}

fn info(path: &Path, name: &str) -> String {
    let connection = Connection::open(path).unwrap();
    store_schema::read_info(&connection, name).unwrap().unwrap()
}

fn set_info(path: &Path, name: &str, value: &str) {
    let connection = Connection::open(path).unwrap();
    store_schema::write_info(&connection, name, value).unwrap();
    connection.close().unwrap();
}

#[test]
fn new_games_get_the_next_number_and_their_positions() {
    let (_folder, path) = database();
    assert_eq!(write(&path, SCHOLAR, None), Ok(1));
    assert_eq!(write(&path, LONDON, None), Ok(2));
    let stored = [(1, "Ada".to_owned(), 5), (2, "Cleo".to_owned(), 4)];
    assert_eq!(games(&path), stored);
    assert_eq!(info(&path, store_schema::POSITIONS_THROUGH_KEY), "2");
    assert_eq!(info(&path, store_schema::HIGHEST_GAME_ID_KEY), "2");
}

#[test]
fn the_same_game_is_stored_once() {
    let (_folder, path) = database();
    assert_eq!(write(&path, LONDON, None), Ok(1));
    assert_eq!(write(&path, SCHOLAR, None), Ok(2));
    assert_eq!(write(&path, LONDON, None), Ok(1));
    assert_eq!(games(&path).len(), 2);
}

#[test]
fn a_replaced_game_keeps_its_number_and_place() {
    let (_folder, path) = database();
    write(&path, SCHOLAR, None).unwrap();
    write(&path, LONDON, None).unwrap();
    let longer = "[White \"Eva\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bb5 {Spanish} a6 *";
    assert_eq!(write(&path, longer, Some(1)), Ok(1));
    let stored = [(1, "Eva".to_owned(), 7), (2, "Cleo".to_owned(), 4)];
    assert_eq!(games(&path), stored);
    let connection = Connection::open(&path).unwrap();
    let mut statement = connection
        .prepare("SELECT black, movetext, ply_count FROM games WHERE id = 1;")
        .unwrap();
    let row: (Option<String>, String, u32) = statement
        .query_row([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap();
    assert_eq!((row.0, row.2), (None, 6));
    assert!(row.1.contains("Spanish"), "{}", row.1);
    assert_eq!(info(&path, store_schema::POSITIONS_THROUGH_KEY), "2");
}

#[test]
fn a_game_that_is_gone_is_not_replaced() {
    let (_folder, path) = database();
    write(&path, SCHOLAR, None).unwrap();
    for gone in [2, u64::from(u32::MAX) + 2] {
        let written = write(&path, LONDON, Some(gone));
        assert_eq!(written, Err(InsertGameError::GameMissing));
    }
    assert_eq!(games(&path), [(1, "Ada".to_owned(), 5)]);
}

#[test]
fn an_index_that_lacks_games_waits_for_its_completion() {
    let (_folder, path) = database();
    write(&path, SCHOLAR, None).unwrap();
    write(&path, LONDON, None).unwrap();
    set_info(&path, store_schema::POSITIONS_THROUGH_KEY, "0");
    let connection = Connection::open(&path).unwrap();
    connection.execute_batch("DELETE FROM positions;").unwrap();
    connection.close().unwrap();
    assert_eq!(write(&path, "[White \"Eva\"]\n\n1. c4 *", None), Ok(3));
    assert_eq!(info(&path, store_schema::POSITIONS_THROUGH_KEY), "0");
    assert!(games(&path).iter().all(|(_, _, positions)| *positions == 0));
}

#[test]
fn numbers_of_deleted_games_are_not_used_again() {
    let (_folder, path) = database();
    write(&path, SCHOLAR, None).unwrap();
    let connection = Connection::open(&path).unwrap();
    connection.execute_batch("DELETE FROM games;").unwrap();
    connection.close().unwrap();
    assert_eq!(write(&path, LONDON, None), Ok(2));
    set_info(&path, store_schema::HIGHEST_GAME_ID_KEY, "4294967295");
    assert!(matches!(
        write(&path, SCHOLAR, None),
        Err(InsertGameError::Failed(_))
    ));
}

#[test]
fn accents_widen_the_search_and_plain_texts_never_narrow_it() {
    let (_folder, path) = database();
    write(&path, SCHOLAR, None).unwrap();
    assert_eq!(info(&path, store_schema::SEARCH_FOLD_KEY), "ascii");
    write(&path, "[White \"Łódź\"]\n\n1. c4 *", None).unwrap();
    assert_eq!(info(&path, store_schema::SEARCH_FOLD_KEY), "full");
    write(&path, LONDON, None).unwrap();
    assert_eq!(info(&path, store_schema::SEARCH_FOLD_KEY), "full");
}

#[test]
fn nothing_is_written_when_a_part_fails() {
    let (_folder, path) = database();
    write(&path, SCHOLAR, None).unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch("ALTER TABLE positions RENAME TO lost;")
        .unwrap();
    connection.close().unwrap();
    assert!(matches!(
        write(&path, LONDON, None),
        Err(InsertGameError::Failed(_))
    ));
    assert!(matches!(
        write(&path, LONDON, Some(1)),
        Err(InsertGameError::Failed(_))
    ));
    let connection = Connection::open(&path).unwrap();
    let white: Vec<String> = connection
        .prepare("SELECT white FROM games;")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(white, ["Ada"]);
}

#[test]
fn unusable_databases_are_refused() {
    let folder = tempdir().unwrap();
    let missing = folder.path().join("missing.duckdb");
    let text = folder.path().join("text.duckdb");
    fs::write(&text, "no database, but some text that is long enough").unwrap();
    let (_newer, newer) = database();
    set_info(&newer, store_schema::FORMAT_VERSION_KEY, "99");
    let (_used, used) = database();
    let _held = hold_in_child_process(&used);
    for (path, error) in [
        (&missing, InsertGameError::NotFound),
        (&text, InsertGameError::NotUsable),
        (&newer, InsertGameError::NotUsable),
        (&used, InsertGameError::InUse),
    ] {
        assert_eq!(write(path, SCHOLAR, None), Err(error));
    }
}
