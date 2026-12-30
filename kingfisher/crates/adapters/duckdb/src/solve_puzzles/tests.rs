#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "unit tests build several small database fixtures and assert directly"
)]

//! Unit tests for deterministic permutation of puzzle indices.

use super::shuffle_cursor::shuffle_index;

fn permutation(total: u64, seed: u64) -> Vec<u64> {
    (0..total)
        .map(|cursor| shuffle_index(cursor, total, seed))
        .collect()
}

fn assert_full_cycle(total: u64) {
    let mut sorted = permutation(total, 42);
    sorted.sort_unstable();
    assert_eq!(sorted, (0..total).collect::<Vec<_>>(), "total {total}");
}

#[test]
fn shuffle_is_a_deterministic_full_cycle_for_each_seed() {
    assert_eq!(shuffle_index(99, 1, 42), 0);
    assert_eq!(
        (0..5)
            .map(|cursor| shuffle_index(cursor, 5, 42))
            .collect::<Vec<_>>(),
        vec![2, 4, 0, 1, 3]
    );
    assert_eq!(
        (0..9)
            .map(|cursor| shuffle_index(cursor, 9, 42))
            .collect::<Vec<_>>(),
        vec![2, 4, 8, 7, 3, 5, 6, 1, 0]
    );
    assert_eq!(
        (0..8)
            .map(|cursor| shuffle_index(cursor, 17, 42))
            .collect::<Vec<_>>(),
        vec![6, 5, 4, 7, 3, 2, 10, 15]
    );
    assert_eq!(
        (0..5)
            .map(|cursor| shuffle_index(cursor, 1000, 7))
            .collect::<Vec<_>>(),
        vec![851, 58, 441, 744, 346]
    );
    assert_eq!(
        shuffle_index(7, (1_u64 << 62) + 1, 3),
        1_420_637_508_561_119_117
    );
    for total in [1, 2, 3, 1000, 65_537] {
        assert_full_cycle(total);
    }
}

#[test]
fn shuffled_neighbours_are_not_visibly_ordered() {
    let values = permutation(65_537, 7);
    let mut consecutive = 0_usize;
    let mut run = 1_usize;
    let mut total_distance = 0_u64;
    for pair in values.windows(2) {
        let difference = pair[0].abs_diff(pair[1]);
        total_distance = total_distance.saturating_add(difference);
        if difference == 1 {
            consecutive += 1;
            run += 1;
        } else {
            run = 1;
        }
        assert!(run < 10, "long ordered run in shuffled neighbours");
    }
    let mean_distance = total_distance as f64 / (values.len() - 1) as f64;
    assert!(mean_distance > 65_537.0 / 4.0, "mean {mean_distance}");
    assert!(
        consecutive < 50,
        "too many consecutive neighbours: {consecutive}"
    );
}

use std::path::Path;

use duckdb::Connection;
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::solve_puzzles::{PuzzleFilter, Rating, RatingRange, SolvePuzzlesError};
use tempfile::tempdir;

use super::{delete_file, detect_schema, find_matches, find_row, open_database, query_info};

fn modern_connection() -> Connection {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(
            "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
             INSERT INTO db_info VALUES
                ('format_version', '1'), ('kind', 'puzzles'),
                ('puzzle_count', '3'), ('min_rating', '1100'), ('max_rating', '1500');
             CREATE TABLE puzzles (
                id UINTEGER NOT NULL, puzzle_key VARCHAR NOT NULL, fen VARCHAR NOT NULL,
                moves VARCHAR NOT NULL, rating USMALLINT NOT NULL,
                rating_deviation USMALLINT NOT NULL, popularity INTEGER NOT NULL,
                nb_plays UINTEGER NOT NULL, theme0 UBIGINT NOT NULL, theme1 UBIGINT NOT NULL,
                theme2 UBIGINT NOT NULL, theme3 UBIGINT NOT NULL
             );
             CREATE TABLE themes (id UINTEGER NOT NULL, name VARCHAR NOT NULL, puzzle_count UINTEGER NOT NULL);
             INSERT INTO themes VALUES (0, 'mate', 2), (300, 'high', 0);
             INSERT INTO puzzles VALUES
                (0, 'a', 'fen', 'moves', 1100, 50, 10, 100, 1, 0, 0, 0),
                (1, 'b', 'fen', 'moves', 1300, 50, 10, 100, 0, 0, 0, 0),
                (2, 'c', 'fen', 'moves', 1500, 50, 10, 100, 1, 0, 0, 0);",
        )
        .unwrap();
    connection
}

fn legacy_connection() -> Connection {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(
            "CREATE TABLE puzzles (
                id INTEGER PRIMARY KEY, fen VARCHAR, moves VARCHAR, rating INTEGER,
                rating_deviation INTEGER, popularity INTEGER, nb_plays INTEGER
             );
             CREATE TABLE themes (id INTEGER, name VARCHAR);
             CREATE TABLE puzzle_themes (puzzle_id INTEGER, theme_id INTEGER);
             INSERT INTO puzzles VALUES
                (10, 'fen', 'moves', 1200, 50, 10, 100),
                (20, 'fen', 'moves', 1600, 50, 10, 100);
             INSERT INTO themes VALUES (1, 'mate');
             INSERT INTO puzzle_themes VALUES (10, 1), (20, 1);",
        )
        .unwrap();
    connection
}

fn range(min: u16, max: u16) -> PuzzleFilter {
    PuzzleFilter::new(RatingRange {
        min: Rating::new(min),
        max: Rating::new(max),
    })
}

#[test]
fn modern_matches_cover_cancellation_themes_and_bad_columns() {
    let connection = modern_connection();
    let path = Path::new("memory.duckdb");
    let cancel = Cancel::new();
    let all = find_matches::modern(&connection, path, &range(1000, 2000), &cancel).unwrap();
    assert_eq!(all.ids, vec![0, 1, 2]);
    let themed = range(1000, 2000).with_themes(vec!["mate".into()]);
    assert_eq!(
        find_matches::modern(&connection, path, &themed, &cancel)
            .unwrap()
            .ids,
        vec![0, 2]
    );
    let missing = range(1000, 2000).with_themes(vec!["nope".into()]);
    assert!(
        find_matches::modern(&connection, path, &missing, &cancel)
            .unwrap()
            .ids
            .is_empty()
    );
    let high = range(1000, 2000).with_themes(vec!["high".into()]);
    assert!(matches!(
        find_matches::modern(&connection, path, &high, &cancel),
        Err(SolvePuzzlesError::DatabaseFailed(_))
    ));
    let stopped = Cancel::new();
    stopped.cancel();
    assert_eq!(
        find_matches::modern(&connection, path, &range(1000, 2000), &stopped).unwrap_err(),
        SolvePuzzlesError::Cancelled
    );
}

#[test]
fn modern_matches_report_a_bad_id_column() {
    let path = Path::new("memory.duckdb");
    let cancel = Cancel::new();
    let wrong = Connection::open_in_memory().unwrap();
    wrong
        .execute_batch(
            "CREATE TABLE themes (id UINTEGER, name VARCHAR, puzzle_count UINTEGER);
             CREATE TABLE puzzles (
                id VARCHAR, rating USMALLINT, theme0 UBIGINT, theme1 UBIGINT,
                theme2 UBIGINT, theme3 UBIGINT
             );
             INSERT INTO puzzles VALUES ('abc', 1200, 0, 0, 0, 0);",
        )
        .unwrap();
    assert!(matches!(
        find_matches::modern(&wrong, path, &range(1000, 2000), &cancel),
        Err(SolvePuzzlesError::DatabaseFailed(_))
    ));
}

#[test]
fn legacy_matches_filter_by_rating_and_theme_and_cancel() {
    let connection = legacy_connection();
    let path = Path::new("memory.duckdb");
    let cancel = Cancel::new();
    let all = find_matches::legacy(&connection, path, &range(1000, 2000), &cancel).unwrap();
    assert_eq!(all.ids, vec![10, 20]);
    let mate = range(1000, 1400).with_themes(vec!["mate".into()]);
    assert_eq!(
        find_matches::legacy(&connection, path, &mate, &cancel)
            .unwrap()
            .ids,
        vec![10]
    );
    let missing = range(1000, 2000).with_themes(vec!["none".into()]);
    assert!(
        find_matches::legacy(&connection, path, &missing, &cancel)
            .unwrap()
            .ids
            .is_empty()
    );
    let stopped = Cancel::new();
    stopped.cancel();
    assert_eq!(
        find_matches::legacy(&connection, path, &range(1000, 2000), &stopped).unwrap_err(),
        SolvePuzzlesError::Cancelled
    );
}

#[test]
fn legacy_matches_without_theme_tables_are_empty() {
    let path = Path::new("memory.duckdb");
    let cancel = Cancel::new();
    let bare = Connection::open_in_memory().unwrap();
    bare.execute_batch(
        "CREATE TABLE puzzles (
            id INTEGER, fen VARCHAR, moves VARCHAR, rating INTEGER,
            rating_deviation INTEGER, popularity INTEGER, nb_plays INTEGER
         );",
    )
    .unwrap();
    let themed = range(1000, 2000).with_themes(vec!["mate".into()]);
    assert!(
        find_matches::legacy(&bare, path, &themed, &cancel)
            .unwrap()
            .ids
            .is_empty()
    );
    assert!(matches!(
        find_matches::legacy(&bare, path, &range(1000, 2000), &Cancel::new()),
        Ok(matches) if matches.ids.is_empty()
    ));
}

#[test]
fn legacy_matches_need_the_puzzles_table() {
    let path = Path::new("memory.duckdb");
    let cancel = Cancel::new();
    let missing_table = Connection::open_in_memory().unwrap();
    assert!(find_matches::legacy(&missing_table, path, &range(0, 4000), &cancel).is_err());
}

#[test]
fn legacy_matches_stop_when_cancelled_during_theme_filtering() {
    let path = Path::new("memory.duckdb");
    let empty_themed = Connection::open_in_memory().unwrap();
    empty_themed
        .execute_batch(
            "CREATE TABLE puzzles (
                id INTEGER, fen VARCHAR, moves VARCHAR, rating INTEGER,
                rating_deviation INTEGER, popularity INTEGER, nb_plays INTEGER
             );
             CREATE TABLE themes (id INTEGER, name VARCHAR);
             CREATE TABLE puzzle_themes (puzzle_id INTEGER, theme_id INTEGER);",
        )
        .unwrap();
    let stopped = Cancel::new();
    stopped.cancel();
    let mate = range(1000, 1400).with_themes(vec!["mate".into()]);
    assert_eq!(
        find_matches::legacy(&empty_themed, path, &mate, &stopped).unwrap_err(),
        SolvePuzzlesError::Cancelled
    );
}

#[test]
fn rows_are_found_by_dense_and_legacy_ids_and_missing_rows_are_errors() {
    let connection = modern_connection();
    let path = Path::new("memory.duckdb");
    let row = find_row::modern(&connection, path, 1).unwrap();
    assert_eq!(row.id.as_str(), "b");
    assert_eq!(row.rating.value(), 1300);
    assert!(matches!(
        find_row::modern(&connection, path, 99),
        Err(SolvePuzzlesError::DatabaseFailed(_))
    ));
    let legacy = legacy_connection();
    let row = find_row::legacy(&legacy, path, 20).unwrap();
    assert_eq!(row.id.as_str(), "20");
    assert_eq!(row.rating.value(), 1600);
    assert!(matches!(
        find_row::legacy(&legacy, path, 99),
        Err(SolvePuzzlesError::DatabaseFailed(_))
    ));
}

#[test]
fn rows_report_bad_columns_as_database_errors() {
    let path = Path::new("memory.duckdb");
    let wrong = Connection::open_in_memory().unwrap();
    wrong
        .execute_batch(
            "CREATE TABLE puzzles (
                id UINTEGER, puzzle_key VARCHAR, fen VARCHAR, moves VARCHAR,
                rating VARCHAR, rating_deviation USMALLINT, popularity INTEGER,
                nb_plays UINTEGER
             );
             INSERT INTO puzzles VALUES (0, 'a', 'f', 'm', 'bad', 50, 10, 100);",
        )
        .unwrap();
    assert!(find_row::modern(&wrong, path, 0).is_err());
}

#[test]
fn modern_info_matches_a_valid_database() {
    let path = Path::new("memory.duckdb");
    let modern = modern_connection();
    let info = query_info::query_info(&modern, path, detect_schema::Schema::Modern).unwrap();
    assert_eq!(info.puzzle_count, 3);
}

#[test]
fn schema_detection_rejects_malformed_and_unrelated_databases() {
    let path = Path::new("memory.duckdb");
    let embedded = Connection::open_in_memory().unwrap();
    embedded
        .execute_batch(
            "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
             INSERT INTO db_info VALUES ('format_version', '0'), ('kind', 'puzzles');",
        )
        .unwrap();
    assert!(matches!(
        detect_schema::detect(&embedded, path),
        Err(SolvePuzzlesError::NotADatabase(_))
    ));
    let unrelated = Connection::open_in_memory().unwrap();
    unrelated
        .execute_batch("CREATE TABLE other (id INTEGER);")
        .unwrap();
    assert!(matches!(
        detect_schema::detect(&unrelated, path),
        Err(SolvePuzzlesError::NotADatabase(_))
    ));
    let broken_info = Connection::open_in_memory().unwrap();
    broken_info
        .execute_batch("CREATE TABLE db_info (name VARCHAR);")
        .unwrap();
    assert!(detect_schema::detect(&broken_info, path).is_err());
}

#[test]
fn modern_info_handles_missing_themes_and_bad_ratings() {
    let path = Path::new("memory.duckdb");
    let no_themes = Connection::open_in_memory().unwrap();
    no_themes
        .execute_batch(
            "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
             INSERT INTO db_info VALUES ('format_version', '1'), ('kind', 'puzzles'),
                ('puzzle_count', '0'), ('min_rating', '0'), ('max_rating', '0');
             CREATE TABLE puzzles (id UINTEGER);",
        )
        .unwrap();
    let info = query_info::query_info(&no_themes, path, detect_schema::Schema::Modern).unwrap();
    assert!(info.themes.is_empty());

    let bad_rating = Connection::open_in_memory().unwrap();
    bad_rating
        .execute_batch(
            "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
             INSERT INTO db_info VALUES ('format_version', '1'), ('kind', 'puzzles'),
                ('puzzle_count', '1'), ('min_rating', 'bad'), ('max_rating', '0');
             CREATE TABLE puzzles (id UINTEGER);
             CREATE TABLE themes (id UINTEGER, name VARCHAR, puzzle_count UINTEGER);",
        )
        .unwrap();
    assert!(matches!(
        query_info::query_info(&bad_rating, path, detect_schema::Schema::Modern),
        Err(SolvePuzzlesError::DatabaseFailed(_))
    ));
}

#[test]
fn legacy_info_reads_counts_and_rejects_negative_ratings() {
    let path = Path::new("memory.duckdb");
    let legacy = legacy_connection();
    let info = query_info::query_info(&legacy, path, detect_schema::Schema::Legacy).unwrap();
    assert_eq!(info.puzzle_count, 2);
    let negative = Connection::open_in_memory().unwrap();
    negative
        .execute_batch(
            "CREATE TABLE puzzles (
                id INTEGER, rating INTEGER, rating_deviation INTEGER,
                popularity INTEGER, nb_plays INTEGER, fen VARCHAR, moves VARCHAR
             );
             INSERT INTO puzzles VALUES (1, -5, 1, 1, 1, 'f', 'm');",
        )
        .unwrap();
    assert!(matches!(
        query_info::query_info(&negative, path, detect_schema::Schema::Legacy),
        Err(SolvePuzzlesError::DatabaseFailed(_))
    ));
}

#[test]
fn empty_legacy_database_has_no_rating_range() {
    let connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch(
            "CREATE TABLE puzzles (
                id INTEGER, fen VARCHAR, moves VARCHAR, rating INTEGER,
                rating_deviation INTEGER, popularity INTEGER, nb_plays INTEGER
             );",
        )
        .unwrap();
    let info = query_info::query_info(
        &connection,
        Path::new("memory.duckdb"),
        detect_schema::Schema::Legacy,
    )
    .unwrap();
    assert_eq!(info.puzzle_count, 0);
    assert_eq!(info.rating_range, None);
}

#[test]
fn open_errors_map_all_message_and_io_kinds() {
    let path = Path::new("/tmp/db.duckdb");
    assert_eq!(
        open_database::map_engine_message(path, "Could not set lock on file"),
        SolvePuzzlesError::Locked(path.to_path_buf())
    );
    assert_eq!(
        open_database::map_engine_message(path, "not a valid DuckDB database file"),
        SolvePuzzlesError::NotADatabase(path.to_path_buf())
    );
    assert_eq!(
        open_database::map_engine_message(path, "Permission denied"),
        SolvePuzzlesError::ReadOnlyFolder(path.to_path_buf())
    );
    assert_eq!(
        open_database::map_engine_message(path, "No space left on device"),
        SolvePuzzlesError::DiskFull(path.to_path_buf())
    );
    assert!(matches!(
        open_database::map_engine_message(path, "something else"),
        SolvePuzzlesError::DatabaseFailed(message) if message == "something else"
    ));
    assert_eq!(
        open_database::map_io(path, &std::io::Error::from(std::io::ErrorKind::NotFound)),
        SolvePuzzlesError::DatabaseNotFound(path.to_path_buf())
    );
    assert_eq!(
        open_database::map_io(
            path,
            &std::io::Error::from(std::io::ErrorKind::PermissionDenied)
        ),
        SolvePuzzlesError::ReadOnlyFolder(path.to_path_buf())
    );
    assert!(matches!(
        open_database::map_io(path, &std::io::Error::other("io")),
        SolvePuzzlesError::DatabaseFailed(_)
    ));
    assert!(matches!(
        open_database::check_path(Path::new("bad\0path")),
        Err(SolvePuzzlesError::DatabaseFailed(_))
    ));
    assert!(matches!(
        open_database::current_identity(&tempdir().unwrap().path().join("missing.duckdb")),
        Err(SolvePuzzlesError::DatabaseNotFound(_))
    ));
    let dir = tempdir().unwrap();
    let empty = dir.path().join("empty.duckdb");
    std::fs::write(&empty, "").unwrap();
    assert!(matches!(
        open_database::current_identity(&empty),
        Err(SolvePuzzlesError::NotADatabase(_))
    ));
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(matches!(
        open_database::open_database(&empty, &cancel),
        Err(SolvePuzzlesError::Cancelled)
    ));
}

#[test]
fn deleting_a_directory_is_reported_and_missing_files_are_ok() {
    let dir = tempdir().unwrap();
    assert_eq!(
        delete_file::delete_database(&dir.path().join("missing")),
        Ok(())
    );
    assert!(matches!(
        delete_file::delete_database(dir.path()),
        Err(SolvePuzzlesError::DatabaseFailed(_))
    ));
    assert!(matches!(
        delete_file::delete_database(Path::new("bad\0path")),
        Err(SolvePuzzlesError::DatabaseFailed(_))
    ));
}
