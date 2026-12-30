//! Tests of the import puzzles job and its events.

#![allow(
    clippy::cognitive_complexity,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::excessive_nesting,
    clippy::too_many_lines,
    reason = "tests drive job slots and assemble complete event sequences"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{
    ImportEvent, ImportJob, ImportProgress, ImportPuzzlesError, ImportPuzzlesFlow,
    ImportPuzzlesPort, ImportRequest, ImportSummary, ImportUpdate, InvalidLine, InvalidLineReason,
};

struct FakeImporter {
    result: Result<ImportSummary, ImportPuzzlesError>,
    events: Vec<ImportEvent>,
    seen: Arc<Mutex<Vec<ImportRequest>>>,
}

impl ImportPuzzlesPort for FakeImporter {
    fn import_puzzles(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportPuzzlesError> {
        self.seen.lock().unwrap().push(job.request.clone());
        for event in &self.events {
            (job.on_event)(event.clone());
        }
        self.result.clone()
    }
}

fn request() -> ImportRequest {
    ImportRequest {
        source: PathBuf::from("/tmp/puzzles.csv"),
        target: PathBuf::from("/tmp/puzzles.duckdb"),
    }
}

fn invalid() -> InvalidLine {
    InvalidLine {
        line: 7,
        reason: InvalidLineReason::IllegalMove,
    }
}

fn progress() -> ImportProgress {
    ImportProgress {
        bytes_read: 100,
        puzzles: 3,
        invalid_lines: 1,
    }
}

async fn next(updates: &mut crate::run_jobs::Updates<ImportUpdate>) -> Option<ImportUpdate> {
    tokio::time::timeout(Duration::from_secs(1), updates.next())
        .await
        .expect("updates timed out")
}

#[tokio::test]
async fn events_and_final_summary_arrive_in_order() {
    let summary = ImportSummary {
        bytes_read: 100,
        puzzles: 3,
        invalid_lines: 1,
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut flow = ImportPuzzlesFlow::new(Arc::new(FakeImporter {
        result: Ok(summary),
        events: vec![
            ImportEvent::Progress(progress()),
            ImportEvent::InvalidLine(invalid()),
        ],
        seen: Arc::clone(&seen),
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .unwrap();
    assert_eq!(
        next(&mut updates).await,
        Some(ImportUpdate::Progress(progress()))
    );
    assert_eq!(
        next(&mut updates).await,
        Some(ImportUpdate::InvalidLine(invalid()))
    );
    assert_eq!(
        next(&mut updates).await,
        Some(ImportUpdate::Finished(Ok(summary)))
    );
    assert_eq!(next(&mut updates).await, None);
    assert_eq!(*seen.lock().unwrap(), vec![request()]);
    assert!(!flow.is_running());
}

#[tokio::test]
async fn port_errors_become_finished_updates() {
    let error = ImportPuzzlesError::AlreadyExists(PathBuf::from("/tmp/puzzles.duckdb"));
    let mut flow = ImportPuzzlesFlow::new(Arc::new(FakeImporter {
        result: Err(error.clone()),
        events: Vec::new(),
        seen: Arc::new(Mutex::new(Vec::new())),
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .unwrap();
    assert_eq!(
        next(&mut updates).await,
        Some(ImportUpdate::Finished(Err(error)))
    );
    assert_eq!(next(&mut updates).await, None);
}

#[tokio::test]
async fn invalid_requests_never_start_a_job() {
    let mut flow = ImportPuzzlesFlow::new(Arc::new(FakeImporter {
        result: Ok(ImportSummary::default()),
        events: Vec::new(),
        seen: Arc::new(Mutex::new(Vec::new())),
    }));
    let runtime = tokio::runtime::Handle::current();
    let mut no_target = request();
    no_target.target = PathBuf::new();
    assert_eq!(
        flow.start(&runtime, no_target).err(),
        Some(ImportPuzzlesError::InvalidTarget)
    );
    let mut no_source = request();
    no_source.source = PathBuf::from("/");
    assert_eq!(
        flow.start(&runtime, no_source).err(),
        Some(ImportPuzzlesError::InvalidTarget)
    );
    assert!(!flow.is_running());
}

#[tokio::test]
async fn cancelling_ends_without_a_finished_update() {
    let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(1);
    let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
    struct WaitingImporter {
        entered: std::sync::mpsc::SyncSender<()>,
        done: std::sync::mpsc::SyncSender<()>,
    }
    impl ImportPuzzlesPort for WaitingImporter {
        fn import_puzzles(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportPuzzlesError> {
            self.entered.send(()).unwrap();
            while !job.cancel.is_cancelled() {
                std::thread::yield_now();
            }
            self.done.send(()).unwrap();
            Err(ImportPuzzlesError::Cancelled)
        }
    }
    let mut flow = ImportPuzzlesFlow::new(Arc::new(WaitingImporter {
        entered: entered_tx,
        done: done_tx,
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .unwrap();
    entered_rx.recv().unwrap();
    assert!(flow.is_running());
    flow.cancel();
    assert!(!flow.is_running());
    done_rx.recv().unwrap();
    assert_eq!(next(&mut updates).await, None);
}

#[test]
fn error_messages_name_the_failure() {
    let path = PathBuf::from("/tmp/x");
    let cases = [
        ImportPuzzlesError::InvalidTarget,
        ImportPuzzlesError::SourceNotFound(path.clone()),
        ImportPuzzlesError::SourceUnreadable(path.clone()),
        ImportPuzzlesError::DamagedSource(path.clone()),
        ImportPuzzlesError::AlreadyExists(path.clone()),
        ImportPuzzlesError::MissingFolder(path.clone()),
        ImportPuzzlesError::ReadOnlyFolder(path.clone()),
        ImportPuzzlesError::DiskFull(path.clone()),
        ImportPuzzlesError::Cancelled,
        ImportPuzzlesError::DatabaseFailed("detail".into()),
    ];
    for error in cases {
        assert!(!error.to_string().is_empty());
    }
    assert!(
        ImportPuzzlesError::SourceNotFound(path)
            .to_string()
            .contains("/tmp/x")
    );
    assert!(
        ImportPuzzlesError::DatabaseFailed("detail".into())
            .to_string()
            .contains("detail")
    );
}
