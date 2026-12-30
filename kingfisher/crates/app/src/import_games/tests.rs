use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{
    Damage, DamageKind, ImportEvent, ImportGamesError, ImportGamesFlow, ImportGamesPort,
    ImportJob, ImportProgress, ImportRequest, ImportSummary, ImportUpdate,
};

struct FakeImporter {
    result: Result<ImportSummary, ImportGamesError>,
    events: Vec<ImportEvent>,
    seen: Arc<Mutex<Vec<ImportRequest>>>,
}

impl ImportGamesPort for FakeImporter {
    fn import_games(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportGamesError> {
        self.seen.lock().unwrap().push(job.request.clone());
        for event in &self.events {
            (job.on_event)(event.clone());
        }
        self.result.clone()
    }
}

fn request() -> ImportRequest {
    ImportRequest {
        database: "/tmp/games.duckdb".into(),
        sources: vec!["/tmp/a.pgn".into()],
    }
}

fn damage() -> Damage {
    Damage {
        source: "/tmp/a.pgn".into(),
        game: 3,
        byte_offset: 40,
        kind: DamageKind::IllegalMove,
    }
}

async fn next(updates: &mut crate::run_jobs::Updates<ImportUpdate>) -> Option<ImportUpdate> {
    tokio::time::timeout(Duration::from_secs(1), updates.next())
        .await
        .expect("updates timed out")
}

#[tokio::test]
async fn progress_damage_and_summary_arrive_in_order() {
    let summary = ImportSummary {
        bytes_read: 10,
        games: 2,
        skipped_games: 1,
        damaged_games: 1,
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut flow = ImportGamesFlow::new(Arc::new(FakeImporter {
        result: Ok(summary),
        events: vec![
            ImportEvent::Progress(ImportProgress {
                bytes_read: 10,
                games: 2,
                damaged_games: 1,
            }),
            ImportEvent::Damaged(damage()),
        ],
        seen: Arc::clone(&seen),
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    assert!(matches!(
        next(&mut updates).await,
        Some(ImportUpdate::Progress(ImportProgress {
            bytes_read: 10,
            games: 2,
            damaged_games: 1
        }))
    ));
    assert_eq!(next(&mut updates).await, Some(ImportUpdate::Damaged(damage())));
    assert_eq!(
        next(&mut updates).await,
        Some(ImportUpdate::Finished(Ok(summary)))
    );
    assert_eq!(next(&mut updates).await, None);
    assert_eq!(*seen.lock().unwrap(), vec![request()]);
    assert!(!flow.is_running());
}

#[tokio::test]
async fn port_errors_are_reported_as_finished() {
    let mut flow = ImportGamesFlow::new(Arc::new(FakeImporter {
        result: Err(ImportGamesError::Locked("/tmp/games.duckdb".into())),
        events: Vec::new(),
        seen: Arc::new(Mutex::new(Vec::new())),
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    assert_eq!(
        next(&mut updates).await,
        Some(ImportUpdate::Finished(Err(ImportGamesError::Locked(
            "/tmp/games.duckdb".into()
        ))))
    );
    assert_eq!(next(&mut updates).await, None);
}

#[tokio::test]
async fn invalid_requests_never_start_a_job() {
    let mut flow = ImportGamesFlow::new(Arc::new(FakeImporter {
        result: Ok(ImportSummary::default()),
        events: Vec::new(),
        seen: Arc::new(Mutex::new(Vec::new())),
    }));
    let runtime = tokio::runtime::Handle::current();
    let mut no_sources = request();
    no_sources.sources.clear();
    assert_eq!(
        flow.start(&runtime, no_sources).err(),
        Some(ImportGamesError::NoSources)
    );
    let mut no_database = request();
    no_database.database = std::path::PathBuf::new();
    assert_eq!(
        flow.start(&runtime, no_database).err(),
        Some(ImportGamesError::InvalidTarget)
    );
    assert!(!flow.is_running());
}

#[tokio::test]
async fn cancelling_an_import_job_ends_without_a_finished_update() {
    let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(1);
    let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
    struct WaitingImporter {
        entered: std::sync::mpsc::SyncSender<()>,
        done: std::sync::mpsc::SyncSender<()>,
    }
    impl ImportGamesPort for WaitingImporter {
        fn import_games(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportGamesError> {
            self.entered.send(()).unwrap();
            while !job.cancel.is_cancelled() {
                std::thread::yield_now();
            }
            self.done.send(()).unwrap();
            Err(ImportGamesError::Cancelled)
        }
    }
    let mut flow = ImportGamesFlow::new(Arc::new(WaitingImporter {
        entered: entered_tx,
        done: done_tx,
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    entered_rx.recv().unwrap();
    assert!(flow.is_running());
    flow.cancel();
    assert!(!flow.is_running());
    done_rx.recv().unwrap();
    assert_eq!(next(&mut updates).await, None);
}

#[test]
fn error_messages_name_the_failure() {
    let messages = [
        ImportGamesError::NoSources.to_string(),
        ImportGamesError::InvalidTarget.to_string(),
        ImportGamesError::SourceNotFound("/tmp/s".into()).to_string(),
        ImportGamesError::SourceUnreadable("/tmp/s".into()).to_string(),
        ImportGamesError::DamagedSource("/tmp/s".into()).to_string(),
        ImportGamesError::DatabaseNotFound("/tmp/d".into()).to_string(),
        ImportGamesError::NotADatabase("/tmp/d".into()).to_string(),
        ImportGamesError::EmptyDatabaseFile("/tmp/d".into()).to_string(),
        ImportGamesError::OlderFormat("/tmp/d".into()).to_string(),
        ImportGamesError::NewerFormat { version: 7 }.to_string(),
        ImportGamesError::Locked("/tmp/d".into()).to_string(),
        ImportGamesError::ReadOnlyFolder("/tmp/d".into()).to_string(),
        ImportGamesError::DiskFull("/tmp/d".into()).to_string(),
        ImportGamesError::Cancelled.to_string(),
        ImportGamesError::DatabaseFailed.to_string(),
    ];
    assert!(messages[0].contains("No source"));
    assert!(messages[1].contains("not valid"));
    assert!(messages[2].contains("/tmp/s"));
    assert!(messages[3].contains("/tmp/s"));
    assert!(messages[4].contains("/tmp/s"));
    assert!(messages[5].contains("/tmp/d"));
    assert!(messages[6].contains("/tmp/d"));
    assert!(messages[7].contains("/tmp/d"));
    assert!(messages[8].contains("/tmp/d"));
    assert!(messages[9].contains('7'));
    assert!(messages[10].contains("/tmp/d"));
    assert!(messages[11].contains("/tmp/d"));
    assert!(messages[12].contains("/tmp/d"));
    assert!(messages[13].contains("cancelled"));
    assert!(messages[14].contains("could not"));
}
