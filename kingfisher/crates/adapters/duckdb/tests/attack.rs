//! Process-level database attacks.
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the kill test re-executes this test binary to interrupt an import from another process"
)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration tests set up fixtures with assertions"
)]

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use kingfisher_app::clean_database::CleanDatabasePort;
use kingfisher_app::create_database::{CreateDatabasePort, CreateDatabaseRequest};
use kingfisher_app::import_games::{
    ImportEvent, ImportGamesError, ImportGamesPort, ImportJob, ImportRequest, ImportSummary,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_duckdb::clean_database::DuckDbCleaner;
use kingfisher_duckdb::create_database::DuckDbCreator;
use kingfisher_duckdb::import_games::DuckDbImporter;
use kingfisher_duckdb::open_database::open_database;

const GAMES: usize = 6000;
const INDEX_GAMES: usize = 1000;
const INDEX_CYCLES: usize = 50;

fn source_text() -> String {
    let mut text = String::new();
    for index in 0..GAMES {
        text.push_str(&format!(
            "[Event \"Attack {index}\"]\n[White \"P{index}\"]\n[Black \"B\"]\n\n1. e4 e5 *\n\n"
        ));
    }
    text
}

fn index_source_text() -> String {
    let mut cycle = String::new();
    for round in 0..INDEX_CYCLES {
        cycle.push_str(&format!(
            "{}. Nf3 Nf6 {}. Ng1 Ng8 ",
            round * 2 + 1,
            round * 2 + 2
        ));
    }
    let mut text = String::new();
    for index in 0..INDEX_GAMES {
        text.push_str(&format!(
            "[Event \"Index {index}\"]\n[White \"P{index}\"]\n[Black \"B\"]\n\n{cycle}*\n\n"
        ));
    }
    text
}

fn create_db(path: &Path) {
    DuckDbCreator::new()
        .create_database(
            &CreateDatabaseRequest {
                target: path.to_path_buf(),
                title: "Attack".into(),
                description: String::new(),
            },
            &Cancel::new(),
        )
        .unwrap();
}

fn run_import(
    db: &Path,
    source: &Path,
    cancel: &Cancel,
    on_event: &mut dyn FnMut(ImportEvent),
) -> Result<ImportSummary, ImportGamesError> {
    let request = ImportRequest {
        database: db.to_path_buf(),
        sources: vec![source.to_path_buf()],
    };
    DuckDbImporter::new().import_games(ImportJob {
        request: &request,
        cancel,
        on_event,
    })
}

fn count(db: &Path, table: &str) -> i64 {
    let connection = duckdb::Connection::open(db).unwrap();
    connection
        .query_row(&format!("SELECT COUNT(*) FROM {table};"), [], |row| {
            row.get(0)
        })
        .unwrap()
}

#[test]
fn kill_during_import_helper() {
    let Ok(db) = std::env::var("KF_ATTACK_DB") else {
        return;
    };
    let source = std::env::var("KF_ATTACK_SOURCE").unwrap();
    let marker = std::env::var("KF_ATTACK_MARKER").unwrap();
    let phase = std::env::var("KF_ATTACK_PHASE").unwrap_or_else(|_| "reading".into());
    let mut written = false;
    let mut on_event = |event: ImportEvent| {
        if let ImportEvent::Progress(progress) = event
            && !written
            && ((phase == "sorting"
                && progress.phase == kingfisher_app::import_games::ImportPhase::Sorting)
                || (phase == "reading" && progress.games > 0))
        {
            written = true;
            std::fs::write(&marker, b"started").unwrap();
        }
    };
    let _ignored = run_import(
        Path::new(&db),
        Path::new(&source),
        &Cancel::new(),
        &mut on_event,
    );
}

#[test]
fn importing_killed_midway_keeps_whole_batches_and_reimport_completes() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("attack.duckdb");
    let source = dir.path().join("games.pgn");
    let marker = dir.path().join("marker");
    create_db(&db);
    std::fs::write(&source, source_text()).unwrap();
    let executable = std::env::current_exe().unwrap();
    let mut child = Command::new(executable)
        .args(["--exact", "kill_during_import_helper", "--nocapture"])
        .env("KF_ATTACK_DB", &db)
        .env("KF_ATTACK_SOURCE", &source)
        .env("KF_ATTACK_MARKER", &marker)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !marker.exists() && Instant::now() < deadline {
        std::thread::yield_now();
    }
    child.kill().unwrap();
    let _status = child.wait().unwrap();
    let partial = count(&db, "games");
    assert!(partial > 0 && partial < GAMES as i64, "partial {partial}");
    assert_eq!(partial % 4096, 0);
    open_database(&db).unwrap();
    let mut events = Vec::new();
    let first = run_import(&db, &source, &Cancel::new(), &mut |event| {
        events.push(event)
    })
    .unwrap();
    assert_eq!(first.games, GAMES as u64 - partial as u64);
    assert_eq!(count(&db, "games"), GAMES as i64);
    let second = run_import(&db, &source, &Cancel::new(), &mut |_| {}).unwrap();
    assert_eq!(second.games, 0);
    assert_eq!(second.skipped_games, GAMES as u64);
    assert_eq!(count(&db, "positions"), GAMES as i64 * 3);
}

#[test]
fn importing_killed_during_index_keeps_all_games_and_index_completes_later() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("index-attack.duckdb");
    let source = dir.path().join("index-games.pgn");
    let marker = dir.path().join("index-marker");
    create_db(&db);
    std::fs::write(&source, index_source_text()).unwrap();
    let executable = std::env::current_exe().unwrap();
    let mut child = Command::new(executable)
        .args(["--exact", "kill_during_import_helper", "--nocapture"])
        .env("KF_ATTACK_DB", &db)
        .env("KF_ATTACK_SOURCE", &source)
        .env("KF_ATTACK_MARKER", &marker)
        .env("KF_ATTACK_PHASE", "sorting")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !marker.exists() && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(marker.exists(), "child did not reach the index phase");
    std::thread::sleep(Duration::from_millis(25));
    child.kill().unwrap();
    let _status = child.wait().unwrap();
    assert_eq!(count(&db, "games"), INDEX_GAMES as i64);
    assert_eq!(count(&db, "positions"), 0);
    let outcome = open_database(&db).unwrap();
    assert_eq!(outcome.database().position_index_boundary().unwrap(), 0);
    drop(outcome);
    DuckDbCleaner.clean_up(&db, &Cancel::new()).unwrap();
    assert_eq!(count(&db, "games"), INDEX_GAMES as i64);
    assert_eq!(count(&db, "positions"), INDEX_GAMES as i64 * 4);
    let outcome = open_database(&db).unwrap();
    assert_eq!(
        outcome.database().position_index_boundary().unwrap(),
        INDEX_GAMES as u32
    );
}
