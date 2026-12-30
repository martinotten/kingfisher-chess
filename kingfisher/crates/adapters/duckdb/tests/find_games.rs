#![allow(
    clippy::too_many_lines,
    clippy::redundant_clone,
    reason = "the integration scenario builds its fixture and checks in one flow"
)]

//! Integration checks for searching while an import is open.

use std::fs;
use std::sync::mpsc;

use kingfisher_app::create_database::{CreateDatabasePort, CreateDatabaseRequest};
use kingfisher_app::filter_games::{BoardCondition, GameFilter};
use kingfisher_app::find_games::{
    FindGamesEvent, FindGamesJob, FindGamesPort, FindGamesRequest, GameOrder,
};
use kingfisher_app::import_games::{ImportEvent, ImportGamesPort, ImportJob, ImportRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_duckdb::create_database::DuckDbCreator;
use kingfisher_duckdb::find_games::DuckDbFinder;
use kingfisher_duckdb::import_games::DuckDbImporter;

#[test]
fn a_search_sees_committed_batches_while_an_import_is_running() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("live.duckdb");
    let source = dir.path().join("games.pgn");
    let mut text = String::new();
    for index in 0..4_200 {
        text.push_str(&format!(
            "[White \"P{index}\"]\n[Black \"B\"]\n\n1. e4 e5 *\n\n"
        ));
    }
    fs::write(&source, text).unwrap();
    DuckDbCreator::new()
        .create_database(
            &CreateDatabaseRequest {
                target: db.clone(),
                title: "Live".into(),
                description: String::new(),
            },
            &Cancel::new(),
        )
        .unwrap();
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    let import_db = db.clone();
    let importer = std::thread::spawn(move || {
        let request = ImportRequest {
            database: import_db,
            sources: vec![source],
        };
        let mut signalled = false;
        let mut on_event = |event: ImportEvent| {
            if signalled {
                return;
            }
            if let ImportEvent::Progress(progress) = event
                && progress.games > 0
            {
                signalled = true;
                started_tx.send(()).unwrap();
                release_rx.recv().unwrap();
            }
        };
        DuckDbImporter::new()
            .import_games(ImportJob {
                request: &request,
                cancel: &Cancel::new(),
                on_event: &mut on_event,
            })
            .unwrap()
    });
    started_rx.recv().unwrap();
    let request = FindGamesRequest {
        database: db.clone(),
        filter: GameFilter::default(),
        condition: Some(BoardCondition::Pieces(Default::default())),
        order: GameOrder::default(),
        after: None,
        limit: 100,
    };
    let mut events = Vec::new();
    let result = DuckDbFinder::new()
        .find_games(FindGamesJob {
            request: &request,
            cancel: &Cancel::new(),
            on_event: &mut |event| events.push(event),
        })
        .unwrap();
    assert_eq!(result.total, Some(4_096));
    assert_eq!(
        events
            .iter()
            .filter_map(|event| match event {
                FindGamesEvent::Hits(rows) => Some(rows.len()),
                _ => None,
            })
            .sum::<usize>(),
        100
    );
    assert!(events.iter().any(|event| matches!(
        event,
        FindGamesEvent::Progress(progress) if progress.matched == 4_096
    )));
    release_tx.send(()).unwrap();
    let summary = importer.join().unwrap();
    assert_eq!(summary.games, 4_200);
}
