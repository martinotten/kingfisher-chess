#![allow(
    clippy::too_many_lines,
    reason = "exhaustive folding tables are easiest to compare in one test"
)]

use duckdb::Connection;
use kingfisher_app::filter_games::{FoldMode, fold_mode_for_text, normalize_search_text};

use std::time::{Duration, Instant};

use super::cancel_running_sql::{QueryInterrupt, should_interrupt};
use super::{interruptible, normalized_sql, read_fold_mode};
use kingfisher_app::run_jobs::Cancel;

#[derive(Debug, PartialEq, Eq)]
enum TestError {
    DatabaseFailed(String),
    Cancelled,
}

#[test]
fn sql_and_rust_folding_agree_for_every_required_character() {
    let connection = Connection::open_in_memory().unwrap();
    let chars: Vec<char> = (0..=0x052F).filter_map(char::from_u32).collect();
    let delimiter = '\u{FFFD}';
    let sql = format!(
        "WITH chars AS (SELECT CAST(code AS INTEGER) AS code, \
         chr(CAST(code AS INTEGER)) AS ch FROM range(0, 1328) AS t(code)), \
         joined AS (SELECT string_agg(ch, chr(65533) ORDER BY code) AS text FROM chars) \
         SELECT {}, {} FROM joined;",
        normalized_sql("text", FoldMode::Full),
        normalized_sql("text", FoldMode::Ascii)
    );
    let (full, ascii): (String, String) = connection
        .query_row(&sql, [], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap();
    let strip_sql = format!(
        "WITH chars AS (SELECT CAST(code AS INTEGER) AS code, \
         chr(CAST(code AS INTEGER)) AS ch FROM range(128, 1328) AS t(code)), \
         joined AS (SELECT string_agg(ch, chr(65533) ORDER BY code) AS text FROM chars) \
         SELECT {} FROM joined;",
        normalized_sql("text", FoldMode::Strip)
    );
    let strip: String = connection
        .query_row(&strip_sql, [], |row| row.get(0))
        .unwrap();
    let full_parts: Vec<&str> = full.split(delimiter).collect();
    let ascii_parts: Vec<&str> = ascii.split(delimiter).collect();
    let strip_parts: Vec<&str> = strip.split(delimiter).collect();
    assert_eq!(full_parts.len(), chars.len());
    assert_eq!(ascii_parts.len(), chars.len());
    assert_eq!(strip_parts.len(), chars.len() - 128);
    let parts = FoldParts {
        full: &full_parts,
        ascii: &ascii_parts,
        strip: &strip_parts,
    };
    for (index, &ch) in chars.iter().enumerate() {
        assert_char_fold(index, ch, &parts);
    }
    for text in [
        "Müller",
        "Straße",
        "Østergaard",
        "Łódź",
        "Æsir œuf þing ŋ ħ ŧ ĸ ŀ ĳ",
        "Άλφα Έργο άέήίόύώ",
        "Ёлка Йод",
        "Müller Άλφα",
    ] {
        assert_sample_fold(&connection, text);
    }
}

struct FoldParts<'a> {
    full: &'a [&'a str],
    ascii: &'a [&'a str],
    strip: &'a [&'a str],
}

fn assert_char_fold(index: usize, ch: char, parts: &FoldParts<'_>) {
    let text = ch.to_string();
    let expected = normalize_search_text(&text);
    let mode = fold_mode_for_text(&text);
    assert_eq!(
        parts.full[index], expected,
        "full expression at U+{:04X}",
        ch as u32
    );
    match mode {
        FoldMode::Ascii => assert_eq!(
            parts.ascii[index], expected,
            "ASCII mode at U+{:04X}",
            ch as u32
        ),
        FoldMode::Strip => assert_eq!(
            parts.strip[index - 128],
            expected,
            "strip mode at U+{:04X}",
            ch as u32
        ),
        FoldMode::Full => {}
    }
    let code = ch as u32;
    if (0x0370..=0x052F).contains(&code) {
        let lower: String = ch.to_lowercase().collect();
        assert_eq!(expected, lower, "Greek/Cyrillic case at U+{code:04X}");
    }
}

fn assert_sample_fold(connection: &Connection, text: &str) {
    let mode = fold_mode_for_text(text);
    let sql = format!(
        "SELECT {} FROM (SELECT ? AS text);",
        normalized_sql("text", mode)
    );
    let folded: String = connection
        .query_row(&sql, duckdb::params![text], |row| row.get(0))
        .unwrap();
    assert_eq!(folded, normalize_search_text(text), "{text} mode {mode:?}");
}

#[test]
fn a_slow_sql_query_is_interrupted_by_cancellation() {
    let connection = Connection::open_in_memory().unwrap();
    connection.set_query_progress_tracking(true).unwrap();
    let progress = connection.progress_handle();
    let cancel = Cancel::new();
    let worker_cancel = cancel.clone();
    let handle = std::thread::spawn(move || {
        interruptible(
            &connection,
            &worker_cancel,
            || {
                connection
                    .query_row(
                        "SELECT SUM(sin(i::DOUBLE)) FROM range(1000000000) t(i);",
                        [],
                        |row| row.get::<_, Option<f64>>(0),
                    )
                    .map(|_| ())
                    .map_err(|error| TestError::DatabaseFailed(error.to_string()))
            },
            || TestError::Cancelled,
        )
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    while !progress.query_progress().is_available() {
        assert!(Instant::now() < deadline, "query did not start");
        std::thread::yield_now();
    }
    cancel.cancel();
    // A query that ran to its end would return `Ok`.
    let result = handle.join().unwrap();
    assert_eq!(result, Err(TestError::Cancelled));
    let cancelled = Cancel::new();
    cancelled.cancel();
    drop(QueryInterrupt::start(
        &Connection::open_in_memory().unwrap(),
        &cancelled,
    ));
}

#[test]
fn a_query_started_just_after_the_cancellation_is_interrupted_too() {
    let connection = Connection::open_in_memory().unwrap();
    let cancel = Cancel::new();
    let slow = || {
        connection.query_row(
            "SELECT SUM(sin(i::DOUBLE)) FROM range(1000000000) t(i);",
            [],
            |row| row.get::<_, Option<f64>>(0),
        )
    };
    let second = interruptible(
        &connection,
        &cancel,
        || {
            cancel.cancel();
            assert!(slow().is_err());
            // DuckDB forgets an interrupt when the next statement begins.
            Ok::<_, TestError>(slow().is_err())
        },
        || TestError::Cancelled,
    );
    assert_eq!(second, Ok(true));
}

#[test]
fn an_interrupt_never_fires_after_its_guard_stopped() {
    assert!(!should_interrupt(true, true));
    assert!(!should_interrupt(true, false));
    assert!(!should_interrupt(false, false));
    assert!(should_interrupt(false, true));
}

fn fold_database(path: &std::path::Path, stored: Option<&str>, white: &str) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE db_info (name VARCHAR PRIMARY KEY, value VARCHAR NOT NULL);
             CREATE TABLE games (
                white VARCHAR, black VARCHAR, event VARCHAR, site VARCHAR,
                round VARCHAR, date VARCHAR, time_control VARCHAR, movetext VARCHAR
             );",
        )
        .unwrap();
    if let Some(stored) = stored {
        connection
            .execute("INSERT INTO db_info VALUES ('search_fold', ?);", [stored])
            .unwrap();
    }
    connection
        .execute("INSERT INTO games (white) VALUES (?);", [white])
        .unwrap();
    connection.execute_batch("CHECKPOINT;").unwrap();
}

#[test]
fn fold_modes_are_read_from_metadata_or_detected_for_older_databases() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("ascii", None, "Alice", FoldMode::Ascii),
        ("strip", None, "Müller", FoldMode::Strip),
        ("full", None, "Straße", FoldMode::Full),
        ("unknown", Some("unknown"), "Müller", FoldMode::Strip),
        ("stored-full", Some("full"), "", FoldMode::Full),
        ("stored-strip", Some("strip"), "", FoldMode::Strip),
        ("stored-ascii", Some("ascii"), "", FoldMode::Ascii),
    ];
    for (name, stored, white, expected) in cases {
        let path = dir.path().join(format!("{name}.duckdb"));
        fold_database(&path, stored, white);
        let connection = Connection::open(&path).unwrap();
        assert_eq!(read_fold_mode(&connection).unwrap(), expected);
    }
}
