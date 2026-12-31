//! Tests of the import puzzles job and its events.

#![allow(
    clippy::cognitive_complexity,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::excessive_nesting,
    clippy::too_many_lines,
    reason = "tests drive job slots and assemble complete event sequences"
)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;

use super::{
    ImportEvent, ImportJob, ImportProgress, ImportPuzzlesError, ImportPuzzlesFlow,
    ImportPuzzlesPort, ImportRequest, ImportSummary, ImportUpdate, InvalidLine, InvalidLineReason,
    ListDownload, ListJob, PuzzleListPort, PuzzleSource,
};
use crate::allow_network::RequestError;

struct FakeImporter {
    result: Result<ImportSummary, ImportPuzzlesError>,
    events: Vec<ImportEvent>,
    seen: Arc<Mutex<Vec<(PathBuf, PathBuf)>>>,
}

impl ImportPuzzlesPort for FakeImporter {
    fn import_puzzles(&self, job: ImportJob<'_>) -> Result<ImportSummary, ImportPuzzlesError> {
        self.seen
            .lock()
            .unwrap()
            .push((job.source.to_path_buf(), job.target.to_path_buf()));
        for event in &self.events {
            (job.on_event)(event.clone());
        }
        self.result.clone()
    }
}

/// Writes nothing, but remembers what it was asked for.
struct FakeLists {
    result: Result<(), ImportPuzzlesError>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl PuzzleListPort for FakeLists {
    fn download(&self, job: ListJob) -> BoxFuture<'static, Result<(), ImportPuzzlesError>> {
        let call = format!("download {}", job.target.display());
        self.calls.lock().unwrap().push(call);
        (job.on_progress)(arrived());
        Box::pin(std::future::ready(self.result.clone()))
    }

    fn discard(&self, list: &Path) {
        let call = format!("discard {}", list.display());
        self.calls.lock().unwrap().push(call);
    }
}

fn arrived() -> ListDownload {
    ListDownload {
        received: 7,
        total: Some(9),
    }
}

fn flow_over(port: impl ImportPuzzlesPort + 'static) -> ImportPuzzlesFlow {
    let lists = FakeLists {
        result: Err(ImportPuzzlesError::Cancelled),
        calls: Arc::default(),
    };
    ImportPuzzlesFlow::new(Arc::new(port), Arc::new(lists))
}

fn request() -> ImportRequest {
    ImportRequest {
        source: PuzzleSource::File(PathBuf::from("/tmp/puzzles.csv")),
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
        source_bytes: 4 * 1024 * 1024,
        puzzles: 3,
        invalid_lines: 1,
    }
}

/// Starts `request` the way a tab does: the action first, then its job.
fn start(
    flow: &mut ImportPuzzlesFlow,
    request: ImportRequest,
) -> Result<crate::run_jobs::Updates<ImportUpdate>, ImportPuzzlesError> {
    flow.apply(super::ImportAction::Start(request.clone()), Duration::ZERO);
    let job = flow.snapshot().job;
    flow.begin_job(&tokio::runtime::Handle::current(), job, request)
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
    let mut flow = flow_over(FakeImporter {
        result: Ok(summary),
        events: vec![
            ImportEvent::Progress(progress()),
            ImportEvent::InvalidLine(invalid()),
        ],
        seen: Arc::clone(&seen),
    });
    let mut updates = start(&mut flow, request()).unwrap();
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
    assert_eq!(
        *seen.lock().unwrap(),
        vec![(
            PathBuf::from("/tmp/puzzles.csv"),
            PathBuf::from("/tmp/puzzles.duckdb")
        )]
    );
    assert!(!flow.is_running());
}

#[tokio::test]
async fn port_errors_become_finished_updates() {
    let error = ImportPuzzlesError::AlreadyExists(PathBuf::from("/tmp/puzzles.duckdb"));
    let mut flow = flow_over(FakeImporter {
        result: Err(error.clone()),
        events: Vec::new(),
        seen: Arc::new(Mutex::new(Vec::new())),
    });
    let mut updates = start(&mut flow, request()).unwrap();
    assert_eq!(
        next(&mut updates).await,
        Some(ImportUpdate::Finished(Err(error)))
    );
    assert_eq!(next(&mut updates).await, None);
}

#[tokio::test]
async fn invalid_requests_never_start_a_job() {
    let mut flow = flow_over(FakeImporter {
        result: Ok(ImportSummary::default()),
        events: Vec::new(),
        seen: Arc::new(Mutex::new(Vec::new())),
    });
    let refused = super::ImportTabPhase::Failed(ImportPuzzlesError::InvalidTarget);
    let mut no_target = request();
    no_target.target = PathBuf::new();
    assert!(start(&mut flow, no_target).is_err());
    assert_eq!(flow.snapshot().phase, refused);
    let mut no_source = request();
    no_source.source = PuzzleSource::File(PathBuf::from("/"));
    assert!(start(&mut flow, no_source).is_err());
    assert_eq!(flow.snapshot().phase, refused);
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
    let mut flow = flow_over(WaitingImporter {
        entered: entered_tx,
        done: done_tx,
    });
    let mut updates = start(&mut flow, request()).unwrap();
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
        ImportPuzzlesError::NoPuzzles(path.clone()),
        ImportPuzzlesError::AlreadyExists(path.clone()),
        ImportPuzzlesError::MissingFolder(path.clone()),
        ImportPuzzlesError::ReadOnlyFolder(path.clone()),
        ImportPuzzlesError::DiskFull(path.clone()),
        ImportPuzzlesError::Cancelled,
        ImportPuzzlesError::DatabaseFailed("detail".into()),
        ImportPuzzlesError::Download(RequestError::Offline),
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

fn tab_flow() -> ImportPuzzlesFlow {
    flow_over(FakeImporter {
        result: Ok(ImportSummary::default()),
        events: Vec::new(),
        seen: Arc::new(Mutex::new(Vec::new())),
    })
}

#[test]
fn acceptance_import_reports_progress_cancel_and_opens_the_finished_database() {
    let mut flow = tab_flow();
    assert_eq!(flow.snapshot().phase, super::ImportTabPhase::Idle);
    let effects = flow.apply(super::ImportAction::Start(request()), Duration::ZERO);
    assert!(matches!(
        effects.as_slice(),
        [super::ImportEffect::Start { job: 1, .. }]
    ));
    let started = flow.snapshot();
    assert_eq!(started.phase, super::ImportTabPhase::Importing);
    assert_eq!(started.source, Some(request().source));
    assert!(started.download.is_none());
    assert_eq!(started.target, Some(PathBuf::from("/tmp/puzzles.duckdb")));
    flow.apply(
        super::ImportAction::Update {
            job: 1,
            update: ImportUpdate::Progress(ImportProgress {
                bytes_read: 2 * 1024 * 1024,
                source_bytes: 4 * 1024 * 1024,
                puzzles: 12,
                invalid_lines: 1,
            }),
        },
        Duration::from_millis(10),
    );
    flow.apply(
        super::ImportAction::Update {
            job: 1,
            update: ImportUpdate::InvalidLine(invalid()),
        },
        Duration::from_millis(20),
    );
    // Updates of older or newer jobs are dropped.
    flow.apply(
        super::ImportAction::Update {
            job: 9,
            update: ImportUpdate::Progress(ImportProgress::default()),
        },
        Duration::from_millis(30),
    );
    let running = flow.snapshot();
    assert_eq!(running.progress.bytes_read, 2 * 1024 * 1024);
    assert_eq!(running.progress.puzzles, 12);
    assert_eq!(running.invalid_lines.as_slice(), &[invalid()]);

    let summary = ImportSummary {
        bytes_read: 3 * 1024 * 1024,
        puzzles: 20,
        invalid_lines: 2,
    };
    let effects = flow.apply(
        super::ImportAction::Update {
            job: 1,
            update: ImportUpdate::Finished(Ok(summary)),
        },
        Duration::from_millis(40),
    );
    assert_eq!(
        effects,
        vec![super::ImportEffect::OpenDatabase(PathBuf::from(
            "/tmp/puzzles.duckdb"
        ))]
    );
    let done = flow.snapshot();
    assert_eq!(done.phase, super::ImportTabPhase::Succeeded(summary));
    assert_eq!(done.progress.puzzles, 20);
    assert_eq!(done.progress.bytes_read, 3 * 1024 * 1024);

    // Cancelling is visible immediately and stale results cannot resurrect the job.
    let effects = flow.apply(
        super::ImportAction::Start(request()),
        Duration::from_millis(50),
    );
    assert!(matches!(
        effects.as_slice(),
        [super::ImportEffect::Start { job: 2, .. }]
    ));
    flow.apply(super::ImportAction::Cancel, Duration::from_millis(60));
    assert_eq!(flow.snapshot().phase, super::ImportTabPhase::Cancelled);
    flow.apply(
        super::ImportAction::Update {
            job: 2,
            update: ImportUpdate::Finished(Ok(summary)),
        },
        Duration::from_millis(70),
    );
    assert_eq!(flow.snapshot().phase, super::ImportTabPhase::Cancelled);

    let effects = flow.apply(
        super::ImportAction::Start(request()),
        Duration::from_millis(80),
    );
    assert!(matches!(
        effects.as_slice(),
        [super::ImportEffect::Start { job: 3, .. }]
    ));
    flow.apply(
        super::ImportAction::Update {
            job: 3,
            update: ImportUpdate::Finished(Err(ImportPuzzlesError::DiskFull(PathBuf::from(
                "/tmp/puzzles.duckdb",
            )))),
        },
        Duration::from_millis(90),
    );
    assert!(matches!(
        flow.snapshot().phase,
        super::ImportTabPhase::Failed(ImportPuzzlesError::DiskFull(_))
    ));
    let bad = request();
    let bad = ImportRequest {
        source: PuzzleSource::File(PathBuf::new()),
        ..bad
    };
    let effects = flow.apply(super::ImportAction::Start(bad), Duration::from_millis(100));
    assert!(effects.is_empty());
    assert!(matches!(
        flow.snapshot().phase,
        super::ImportTabPhase::Failed(ImportPuzzlesError::InvalidTarget)
    ));
}

#[test]
fn snapshot_default_and_idle_importing_flags_cover_initial_and_cancelled_states() {
    let default = super::ImportSnapshot::default();
    assert_eq!(default.job, 0);
    assert_eq!(default.phase, super::ImportTabPhase::Idle);
    assert!(default.source.is_none() && default.target.is_none());
    assert!(default.invalid_lines.is_empty());
    let mut flow = tab_flow();
    assert!(flow.is_idle());
    assert!(!flow.is_importing());
    flow.apply(super::ImportAction::Cancel, Duration::ZERO);
    assert_eq!(flow.snapshot().phase, super::ImportTabPhase::Idle);
    flow.apply(super::ImportAction::Start(request()), Duration::ZERO);
    assert!(!flow.is_idle());
    assert!(flow.is_importing());
    flow.apply(
        super::ImportAction::Update {
            job: 1,
            update: ImportUpdate::Finished(Err(ImportPuzzlesError::Cancelled)),
        },
        Duration::ZERO,
    );
    assert_eq!(flow.snapshot().phase, super::ImportTabPhase::Cancelled);
}

#[tokio::test]
async fn begin_job_rejects_stale_and_invalid_requests_and_runs_the_active_job() {
    let mut flow = tab_flow();
    let runtime = tokio::runtime::Handle::current();
    flow.apply(super::ImportAction::Start(request()), Duration::ZERO);
    assert_eq!(
        flow.begin_job(&runtime, 9, request()).err(),
        Some(ImportPuzzlesError::Cancelled)
    );
    let invalid = ImportRequest {
        source: PuzzleSource::File(PathBuf::new()),
        ..request()
    };
    assert_eq!(
        flow.begin_job(&runtime, 1, invalid).err(),
        Some(ImportPuzzlesError::InvalidTarget)
    );
    let mut updates = flow.begin_job(&runtime, 1, request()).unwrap();
    assert_eq!(
        next(&mut updates).await,
        Some(ImportUpdate::Finished(Ok(ImportSummary::default())))
    );
}

#[test]
fn resetting_a_finished_import_returns_to_an_empty_idle_form() {
    let mut flow = tab_flow();
    flow.apply(super::ImportAction::Start(request()), Duration::ZERO);
    flow.apply(
        super::ImportAction::Update {
            job: 1,
            update: ImportUpdate::Finished(Ok(ImportSummary {
                bytes_read: 20,
                puzzles: 2,
                invalid_lines: 1,
            })),
        },
        Duration::ZERO,
    );
    assert!(matches!(
        flow.snapshot().phase,
        super::ImportTabPhase::Succeeded(_)
    ));
    flow.apply(super::ImportAction::Reset, Duration::ZERO);
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.phase, super::ImportTabPhase::Idle);
    assert!(snapshot.source.is_none());
    assert!(snapshot.target.is_none());
    assert_eq!(snapshot.progress, ImportProgress::default());
    assert!(snapshot.invalid_lines.is_empty());
}

#[test]
fn invalid_lines_keep_the_first_hundred_count_all_and_share_snapshot_arcs() {
    let mut flow = tab_flow();
    flow.apply(super::ImportAction::Start(request()), Duration::ZERO);
    let first = flow.snapshot();
    let second = flow.snapshot();
    assert!(Arc::ptr_eq(&first.invalid_lines, &second.invalid_lines));
    for line in 1..=150 {
        flow.apply(
            super::ImportAction::Update {
                job: 1,
                update: ImportUpdate::InvalidLine(InvalidLine {
                    line,
                    reason: InvalidLineReason::BadLine,
                }),
            },
            Duration::from_millis(line),
        );
    }
    flow.apply(
        super::ImportAction::Update {
            job: 1,
            update: ImportUpdate::Progress(ImportProgress {
                bytes_read: 10,
                source_bytes: 4 * 1024 * 1024,
                puzzles: 1,
                invalid_lines: 150,
            }),
        },
        Duration::from_millis(151),
    );
    let snap = flow.snapshot();
    assert_eq!(snap.invalid_lines.len(), super::INVALID_LINE_LIMIT);
    assert_eq!(snap.invalid_lines.first().unwrap().line, 1);
    assert_eq!(snap.invalid_lines.last().unwrap().line, 100);
    assert_eq!(snap.progress.invalid_lines, 150);
    let again = flow.snapshot();
    assert!(Arc::ptr_eq(&snap.invalid_lines, &again.invalid_lines));
    flow.apply(
        super::ImportAction::Update {
            job: 1,
            update: ImportUpdate::Progress(ImportProgress {
                bytes_read: 10,
                source_bytes: 4 * 1024 * 1024,
                puzzles: 1,
                invalid_lines: 120,
            }),
        },
        Duration::from_millis(152),
    );
    assert_eq!(flow.snapshot().progress.invalid_lines, 150);
    flow.apply(
        super::ImportAction::Update {
            job: 1,
            update: ImportUpdate::InvalidLine(InvalidLine {
                line: 151,
                reason: InvalidLineReason::BadLine,
            }),
        },
        Duration::from_millis(153),
    );
    let capped = flow.snapshot();
    assert_eq!(capped.invalid_lines.len(), 100);
    assert_eq!(capped.progress.invalid_lines, 150);
    assert!(Arc::ptr_eq(&again.invalid_lines, &capped.invalid_lines));
    flow.apply(
        super::ImportAction::Update {
            job: 1,
            update: ImportUpdate::Progress(ImportProgress {
                bytes_read: 10,
                source_bytes: 4 * 1024 * 1024,
                puzzles: 1,
                invalid_lines: 151,
            }),
        },
        Duration::from_millis(154),
    );
    assert_eq!(flow.snapshot().progress.invalid_lines, 151);
}

/// Runs a download with the given outcomes; returns what the user hears and what was called.
async fn run_download(
    downloaded: Result<(), ImportPuzzlesError>,
    stored: Result<ImportSummary, ImportPuzzlesError>,
) -> (Vec<ImportUpdate>, Vec<String>, Vec<(PathBuf, PathBuf)>) {
    let (calls, seen) = (Arc::default(), Arc::default());
    let importer = FakeImporter {
        result: stored,
        events: Vec::new(),
        seen: Arc::clone(&seen),
    };
    let lists = FakeLists {
        result: downloaded,
        calls: Arc::clone(&calls),
    };
    let mut flow = ImportPuzzlesFlow::new(Arc::new(importer), Arc::new(lists));
    let request = ImportRequest {
        source: PuzzleSource::Lichess,
        ..request()
    };
    let mut updates = start(&mut flow, request).unwrap();
    let mut heard = Vec::new();
    while let Some(update) = next(&mut updates).await {
        heard.push(update);
    }
    let (calls, seen) = (calls.lock().unwrap().clone(), seen.lock().unwrap().clone());
    (heard, calls, seen)
}

const LIST: &str = "/tmp/puzzles.download.csv.zst";

#[tokio::test]
async fn the_list_of_lichess_is_downloaded_stored_and_deleted() {
    let summary = ImportSummary::default();
    let (heard, calls, seen) = run_download(Ok(()), Ok(summary)).await;
    let expected = [
        ImportUpdate::Downloading(arrived()),
        ImportUpdate::Finished(Ok(summary)),
    ];
    assert_eq!(heard, expected);
    assert_eq!(
        calls,
        [format!("download {LIST}"), format!("discard {LIST}")]
    );
    let target = PathBuf::from("/tmp/puzzles.duckdb");
    assert_eq!(seen, [(PathBuf::from(LIST), target)]);
}

#[tokio::test]
async fn nothing_is_stored_when_the_download_fails() {
    let offline = ImportPuzzlesError::Download(RequestError::Offline);
    let stored = Ok(ImportSummary::default());
    let (heard, _, seen) = run_download(Err(offline.clone()), stored).await;
    assert_eq!(heard.last(), Some(&ImportUpdate::Finished(Err(offline))));
    assert!(seen.is_empty());
}

#[tokio::test]
async fn a_damaged_download_is_deleted_and_blamed_on_the_download() {
    let list = || PathBuf::from(LIST);
    let unusable = ImportPuzzlesError::Download(RequestError::Malformed);
    let full = ImportPuzzlesError::DiskFull(PathBuf::from("/tmp"));
    for (stored, told) in [
        (ImportPuzzlesError::DamagedSource(list()), unusable.clone()),
        (ImportPuzzlesError::NoPuzzles(list()), unusable.clone()),
        (ImportPuzzlesError::SourceNotFound(list()), unusable.clone()),
        (ImportPuzzlesError::SourceUnreadable(list()), unusable),
        (full.clone(), full),
    ] {
        let (heard, calls, _) = run_download(Ok(()), Err(stored)).await;
        assert_eq!(heard.last(), Some(&ImportUpdate::Finished(Err(told))));
        assert_eq!(calls.last(), Some(&format!("discard {LIST}")));
    }
}

#[test]
fn the_download_shows_until_puzzles_are_stored_or_the_import_ends() {
    let mut flow = tab_flow();
    let lichess = ImportRequest {
        source: PuzzleSource::Lichess,
        ..request()
    };
    let update = |job, update| super::ImportAction::Update { job, update };
    for end in 0..4 {
        flow.apply(super::ImportAction::Start(lichess.clone()), Duration::ZERO);
        assert_eq!(flow.snapshot().download, Some(ListDownload::default()));
        let job = flow.snapshot().job;
        flow.apply(
            update(job, ImportUpdate::Downloading(arrived())),
            Duration::ZERO,
        );
        assert_eq!(flow.snapshot().download, Some(arrived()));
        let ending = match end {
            0 => update(job, ImportUpdate::Progress(progress())),
            1 => update(
                job,
                ImportUpdate::Finished(Err(ImportPuzzlesError::Cancelled)),
            ),
            2 => super::ImportAction::Cancel,
            _ => super::ImportAction::Reset,
        };
        flow.apply(ending, Duration::ZERO);
        assert_eq!(flow.snapshot().download, None, "ending {end}");
    }
}

#[test]
fn a_cancelled_request_is_no_failed_download() {
    let cancelled = ImportPuzzlesError::from(RequestError::Cancelled);
    assert_eq!(cancelled, ImportPuzzlesError::Cancelled);
    let offline = ImportPuzzlesError::from(RequestError::Offline);
    assert_eq!(offline, ImportPuzzlesError::Download(RequestError::Offline));
}
