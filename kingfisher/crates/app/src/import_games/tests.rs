use std::sync::{Arc, Mutex};

use super::{
    Damage, DamageKind, ImportEvent, ImportGamesError, ImportGamesFlow, ImportGamesPort, ImportJob,
    ImportPhase, ImportProgress, ImportRequest, ImportSummary,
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

#[test]
fn progress_damage_and_summary_arrive_in_order() {
    let summary = ImportSummary {
        bytes_read: 10,
        games: 2,
        skipped_games: 1,
        damaged_games: 1,
    };
    let expected = vec![
        ImportEvent::Progress(ImportProgress {
            bytes_read: 10,
            bytes_total: 20,
            games: 2,
            damaged_games: 1,
            phase: ImportPhase::Reading,
        }),
        ImportEvent::Damaged(damage()),
    ];
    let seen = Arc::new(Mutex::new(Vec::new()));
    let flow = ImportGamesFlow::new(Arc::new(FakeImporter {
        result: Ok(summary),
        events: expected.clone(),
        seen: Arc::clone(&seen),
    }));
    let mut events = Vec::new();
    let result = flow.run(&request(), &crate::run_jobs::Cancel::new(), &mut |event| {
        events.push(event);
    });
    assert_eq!(result, Ok(summary));
    assert_eq!(events, expected);
    assert_eq!(*seen.lock().unwrap(), vec![request()]);
}

#[test]
fn port_errors_are_returned() {
    let flow = ImportGamesFlow::new(Arc::new(FakeImporter {
        result: Err(ImportGamesError::Locked("/tmp/games.duckdb".into())),
        events: Vec::new(),
        seen: Arc::new(Mutex::new(Vec::new())),
    }));
    assert_eq!(
        flow.run(&request(), &crate::run_jobs::Cancel::new(), &mut |_| {}),
        Err(ImportGamesError::Locked("/tmp/games.duckdb".into()))
    );
}

#[test]
fn invalid_requests_never_start_work() {
    let flow = ImportGamesFlow::new(Arc::new(FakeImporter {
        result: Ok(ImportSummary::default()),
        events: Vec::new(),
        seen: Arc::new(Mutex::new(Vec::new())),
    }));
    let cancel = crate::run_jobs::Cancel::new();
    let mut no_sources = request();
    no_sources.sources.clear();
    assert_eq!(
        flow.run(&no_sources, &cancel, &mut |_| {}),
        Err(ImportGamesError::NoSources)
    );
    let mut no_database = request();
    no_database.database = std::path::PathBuf::new();
    assert_eq!(
        flow.run(&no_database, &cancel, &mut |_| {}),
        Err(ImportGamesError::InvalidTarget)
    );
}

#[test]
fn error_messages_name_the_failure() {
    let path = std::path::Path::new("/tmp/d");
    let messages = [
        ImportGamesError::NoSources.to_string(),
        ImportGamesError::InvalidTarget.to_string(),
        ImportGamesError::SourceNotFound(path.into()).to_string(),
        ImportGamesError::SourceUnreadable(path.into()).to_string(),
        ImportGamesError::DamagedSource(path.into()).to_string(),
        ImportGamesError::DatabaseNotFound(path.into()).to_string(),
        ImportGamesError::NotADatabase(path.into()).to_string(),
        ImportGamesError::EmptyDatabaseFile(path.into()).to_string(),
        ImportGamesError::OlderFormat(path.into()).to_string(),
        ImportGamesError::NewerFormat { version: 7 }.to_string(),
        ImportGamesError::Locked(path.into()).to_string(),
        ImportGamesError::ReadOnlyFolder(path.into()).to_string(),
        ImportGamesError::DiskFull(path.into()).to_string(),
        ImportGamesError::Cancelled.to_string(),
        ImportGamesError::DatabaseFailed("detail".into()).to_string(),
    ];
    let expected = [
        "no source",
        "not valid",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "7",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "cancelled",
        "could not",
    ];
    for (message, needle) in messages.iter().zip(expected) {
        assert!(message.contains(needle), "{message} lacks {needle}");
    }
}
