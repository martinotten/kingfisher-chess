use std::fs;
use std::path::{Path, PathBuf};

use duckdb::Connection;
use kingfisher_app::clean_database::{CleanDatabaseError, CleanDatabasePort};
use kingfisher_app::run_jobs::Cancel;
use tempfile::{TempDir, tempdir};

use super::DuckDbCleaner;
use crate::open_database::{open_database, open_read_only_for_search, store_schema};

/// A database with one empty game.
fn database(name: &str) -> (TempDir, PathBuf) {
    let folder = tempdir().unwrap();
    let path = folder.path().join(name);
    let connection = Connection::open(&path).unwrap();
    store_schema::create_schema(&connection, "Mine", "My games").unwrap();
    connection
        .execute_batch(
            "INSERT INTO games (id, fingerprint, ply_count, moves, tag_names, tag_values)
             VALUES (1, 1, 0, '', '', '');",
        )
        .unwrap();
    connection.close().unwrap();
    (folder, path)
}

fn games(path: &Path) -> u64 {
    let connection = Connection::open(path).unwrap();
    connection
        .query_row("SELECT COUNT(*) FROM games;", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn a_database_in_use_is_left_alone() {
    let (folder, path) = database("mine.duckdb");
    let clean = || DuckDbCleaner.clean_up(&path, &Cancel::new());
    let search = open_read_only_for_search(&path).unwrap();
    assert_eq!(clean(), Err(CleanDatabaseError::InUse));
    drop(search);
    let opened = open_database(&path).unwrap();
    assert_eq!(clean(), Err(CleanDatabaseError::InUse));
    drop(opened);
    let lock = crate::open_database::lock_database::hold_in_child_process(&path);
    assert_eq!(clean(), Err(CleanDatabaseError::InUse));
    assert_eq!(
        DuckDbCleaner.delete_games(&path, &[1]),
        Err(CleanDatabaseError::InUse)
    );
    drop(lock);
    assert_eq!(games(&path), 1);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    assert_eq!(clean().unwrap().empty_games, 1);
}

#[test]
fn files_that_are_no_usable_database_are_refused() {
    let folder = tempdir().unwrap();
    let missing = folder.path().join("missing.duckdb");
    let text = folder.path().join("text.duckdb");
    fs::write(&text, "no database, but some text that is long enough").unwrap();
    let (_other, newer) = database("newer.duckdb");
    let connection = Connection::open(&newer).unwrap();
    store_schema::write_info(&connection, store_schema::FORMAT_VERSION_KEY, "99").unwrap();
    connection.close().unwrap();
    for (path, error) in [
        (&missing, CleanDatabaseError::NotFound),
        (&text, CleanDatabaseError::NotUsable),
        (&newer, CleanDatabaseError::NotUsable),
    ] {
        let cleaned = DuckDbCleaner.clean_up(path, &Cancel::new());
        assert_eq!(cleaned, Err(error.clone()));
        assert_eq!(DuckDbCleaner.delete_games(path, &[1]), Err(error));
    }
    assert_eq!(games(&newer), 1);
}

#[test]
fn a_short_reading_only_delays_the_cleaning() {
    let (_folder, path) = database("mine.duckdb");
    let search = open_read_only_for_search(&path).unwrap();
    let report = std::thread::scope(|scope| {
        let work = scope.spawn(|| DuckDbCleaner.clean_up(&path, &Cancel::new()));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!work.is_finished());
        drop(search);
        work.join().unwrap()
    });
    assert_eq!(report.unwrap().empty_games, 1);
}
