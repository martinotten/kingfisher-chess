#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests drive a Tokio job slot; production runtimes belong to desktop"
)]

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{
    ExportGamesError, ExportGamesFlow, ExportGamesPort, ExportJob, ExportProgress, ExportRequest,
    ExportSelection, ExportSummary, ExportTargetPort, ExportUpdate, GameId, PgnWriter,
};

struct FakeWriter {
    target: Arc<FakeTarget>,
}

struct FakeTarget {
    bytes: Mutex<Vec<u8>>,
    committed: Mutex<bool>,
    aborted: Mutex<bool>,
}

impl FakeTarget {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            bytes: Mutex::new(Vec::new()),
            committed: Mutex::new(false),
            aborted: Mutex::new(false),
        })
    }
}

impl PgnWriter for FakeWriter {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ExportGamesError> {
        self.target.bytes.lock().unwrap().extend_from_slice(bytes);
        Ok(())
    }

    fn commit(self: Box<Self>) -> Result<(), ExportGamesError> {
        *self.target.committed.lock().unwrap() = true;
        Ok(())
    }

    fn abort(self: Box<Self>) {
        *self.target.aborted.lock().unwrap() = true;
    }
}

struct FakeExporter {
    target: Arc<FakeTarget>,
    games: Vec<String>,
    error: Option<ExportGamesError>,
    cancel_itself: bool,
    writer_error: Option<ExportGamesError>,
}

impl ExportTargetPort for FakeExporter {
    fn open_writer(&self, _target: &Path) -> Result<Box<dyn PgnWriter>, ExportGamesError> {
        if let Some(error) = &self.writer_error {
            return Err(error.clone());
        }
        Ok(Box::new(FakeWriter {
            target: Arc::clone(&self.target),
        }))
    }

    fn discard(&self, _target: &Path) {
        self.target.bytes.lock().unwrap().clear();
    }
}

impl ExportGamesPort for FakeExporter {
    fn export_games(&self, job: ExportJob<'_>) -> Result<(), ExportGamesError> {
        for game in &self.games {
            (job.write_game)(game)?;
        }
        if self.cancel_itself {
            job.cancel.cancel();
        }
        match &self.error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
}

struct CommitFailingWriter {
    target: Arc<FakeTarget>,
}

impl PgnWriter for CommitFailingWriter {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ExportGamesError> {
        self.target.bytes.lock().unwrap().extend_from_slice(bytes);
        Ok(())
    }

    fn commit(self: Box<Self>) -> Result<(), ExportGamesError> {
        Err(ExportGamesError::DiskFull("/tmp/out.pgn".into()))
    }

    fn abort(self: Box<Self>) {
        *self.target.aborted.lock().unwrap() = true;
    }
}

struct CommitFailingExporter {
    target: Arc<FakeTarget>,
}

impl ExportTargetPort for CommitFailingExporter {
    fn open_writer(&self, _target: &Path) -> Result<Box<dyn PgnWriter>, ExportGamesError> {
        Ok(Box::new(CommitFailingWriter {
            target: Arc::clone(&self.target),
        }))
    }

    fn discard(&self, _target: &Path) {}
}

impl ExportGamesPort for CommitFailingExporter {
    fn export_games(&self, job: ExportJob<'_>) -> Result<(), ExportGamesError> {
        (job.write_game)("1. e4 *\n\n")
    }
}

fn wait_for_cancel(cancel: &crate::run_jobs::Cancel) {
    while !cancel.is_cancelled() {
        std::thread::yield_now();
    }
}

fn request() -> ExportRequest {
    ExportRequest {
        database: "/tmp/games.duckdb".into(),
        target: "/tmp/out.pgn".into(),
        selection: ExportSelection::Games(vec![GameId(7)]),
    }
}

fn exporter(target: &Arc<FakeTarget>, games: Vec<&str>) -> Arc<FakeExporter> {
    Arc::new(FakeExporter {
        target: Arc::clone(target),
        games: games.into_iter().map(str::to_owned).collect(),
        error: None,
        cancel_itself: false,
        writer_error: None,
    })
}

fn flow<T>(port: Arc<T>) -> ExportGamesFlow
where
    T: ExportGamesPort + ExportTargetPort + 'static,
{
    let target: Arc<dyn ExportTargetPort> = port.clone();
    ExportGamesFlow::new(port, target)
}

async fn next(updates: &mut crate::run_jobs::Updates<ExportUpdate>) -> Option<ExportUpdate> {
    tokio::time::timeout(Duration::from_secs(1), updates.next())
        .await
        .expect("updates timed out")
}

#[tokio::test]
async fn games_are_written_committed_and_summarised() {
    let target = FakeTarget::new();
    let mut flow = flow(exporter(&target, vec!["1. e4 *\n\n", "1. d4 *\n\n"]));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    let mut progress = None;
    let mut finished = None;
    while let Some(update) = next(&mut updates).await {
        match update {
            ExportUpdate::Progress(value) => progress = Some(value),
            ExportUpdate::Finished(result) => finished = Some(result),
        }
    }
    assert_eq!(
        finished,
        Some(Ok(ExportSummary {
            games: 2,
            bytes: 18
        }))
    );
    assert_eq!(
        progress,
        Some(ExportProgress {
            games: 2,
            bytes: 18
        })
    );
    assert_eq!(&*target.bytes.lock().unwrap(), b"1. e4 *\n\n1. d4 *\n\n");
    assert!(*target.committed.lock().unwrap());
    assert!(!*target.aborted.lock().unwrap());
    assert!(!flow.is_running());
    flow.cancel();
    assert!(!flow.is_running());
}

#[tokio::test]
async fn a_streaming_error_aborts_the_temporary_file() {
    let target = FakeTarget::new();
    let mut fake = FakeExporter {
        target: Arc::clone(&target),
        games: vec!["1. e4 *\n\n".to_owned()],
        error: Some(ExportGamesError::Failed("detail".into())),
        cancel_itself: false,
        writer_error: None,
    };
    fake.error = Some(ExportGamesError::Failed("detail".into()));
    let mut flow = flow(Arc::new(fake));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    let mut finished = None;
    while let Some(update) = next(&mut updates).await {
        if let ExportUpdate::Finished(result) = update {
            finished = Some(result);
        }
    }
    assert_eq!(
        finished,
        Some(Err(ExportGamesError::Failed("detail".into())))
    );
    assert!(*target.aborted.lock().unwrap());
    assert!(!*target.committed.lock().unwrap());
}

#[tokio::test]
async fn cancelling_during_streaming_aborts_instead_of_committing() {
    let target = FakeTarget::new();
    let fake = FakeExporter {
        target: Arc::clone(&target),
        games: vec!["1. e4 *\n\n".to_owned()],
        error: None,
        cancel_itself: true,
        writer_error: None,
    };
    let mut flow = flow(Arc::new(fake));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    let mut finished = None;
    while let Some(update) = next(&mut updates).await {
        if let ExportUpdate::Finished(result) = update {
            finished = Some(result);
        }
    }
    assert_eq!(finished, Some(Err(ExportGamesError::Cancelled)));
    assert!(*target.aborted.lock().unwrap());
    assert!(!*target.committed.lock().unwrap());
}

#[tokio::test]
async fn a_writer_open_error_is_reported_without_writing() {
    let target = FakeTarget::new();
    let fake = FakeExporter {
        target: Arc::clone(&target),
        games: Vec::new(),
        error: None,
        cancel_itself: false,
        writer_error: Some(ExportGamesError::TargetReadOnly("/tmp/out.pgn".into())),
    };
    let mut flow = flow(Arc::new(fake));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    let mut finished = None;
    while let Some(update) = next(&mut updates).await {
        if let ExportUpdate::Finished(result) = update {
            finished = Some(result);
        }
    }
    assert_eq!(
        finished,
        Some(Err(ExportGamesError::TargetReadOnly("/tmp/out.pgn".into())))
    );
    assert!(!*target.committed.lock().unwrap());
    assert!(!*target.aborted.lock().unwrap());
}

#[tokio::test]
async fn a_commit_error_is_reported() {
    let target = FakeTarget::new();
    let mut flow = flow(Arc::new(CommitFailingExporter {
        target: Arc::clone(&target),
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    let mut finished = None;
    while let Some(update) = next(&mut updates).await {
        if let ExportUpdate::Finished(result) = update {
            finished = Some(result);
        }
    }
    assert_eq!(
        finished,
        Some(Err(ExportGamesError::DiskFull("/tmp/out.pgn".into())))
    );
}

#[tokio::test]
async fn invalid_requests_never_start_a_job() {
    let target = FakeTarget::new();
    let mut flow = flow(exporter(&target, Vec::new()));
    let runtime = tokio::runtime::Handle::current();
    let mut bad_database = request();
    bad_database.database = std::path::PathBuf::new();
    assert_eq!(
        flow.start(&runtime, bad_database).err(),
        Some(ExportGamesError::InvalidTarget)
    );
    let mut bad_target = request();
    bad_target.target = std::path::PathBuf::new();
    assert_eq!(
        flow.start(&runtime, bad_target).err(),
        Some(ExportGamesError::InvalidTarget)
    );
    assert!(!flow.is_running());
}

#[tokio::test]
async fn a_pre_cancelled_job_returns_cancelled_without_opening_a_writer() {
    struct CancelBeforeExport(Arc<FakeTarget>);
    impl ExportTargetPort for CancelBeforeExport {
        fn open_writer(&self, _target: &Path) -> Result<Box<dyn PgnWriter>, ExportGamesError> {
            Ok(Box::new(FakeWriter {
                target: Arc::clone(&self.0),
            }))
        }

        fn discard(&self, _target: &Path) {}
    }
    impl ExportGamesPort for CancelBeforeExport {
        fn export_games(&self, job: ExportJob<'_>) -> Result<(), ExportGamesError> {
            job.cancel.cancel();
            (job.write_game)("1. e4 *\n\n")
        }
    }
    let target = FakeTarget::new();
    let mut flow = flow(Arc::new(CancelBeforeExport(Arc::clone(&target))));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("valid request");
    let mut finished = None;
    while let Some(update) = next(&mut updates).await {
        if let ExportUpdate::Finished(result) = update {
            finished = Some(result);
        }
    }
    assert_eq!(finished, Some(Err(ExportGamesError::Cancelled)));
    assert!(*target.aborted.lock().unwrap());
}

#[test]
fn error_messages_name_the_failure() {
    let path = std::path::Path::new("/tmp/d");
    let messages = [
        ExportGamesError::InvalidTarget.to_string(),
        ExportGamesError::DatabaseNotFound(path.into()).to_string(),
        ExportGamesError::NotADatabase(path.into()).to_string(),
        ExportGamesError::EmptyDatabaseFile(path.into()).to_string(),
        ExportGamesError::OlderFormat(path.into()).to_string(),
        ExportGamesError::Locked(path.into()).to_string(),
        ExportGamesError::ReadOnlyFolder(path.into()).to_string(),
        ExportGamesError::TargetReadOnly(path.into()).to_string(),
        ExportGamesError::DiskFull(path.into()).to_string(),
        ExportGamesError::Cancelled.to_string(),
        ExportGamesError::Failed("detail".into()).to_string(),
    ];
    let expected = [
        "not valid",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "/tmp/d",
        "cancelled",
        "failed",
    ];
    for (message, needle) in messages.iter().zip(expected) {
        assert!(message.contains(needle), "{message} lacks {needle}");
    }
}

#[tokio::test]
async fn cancelling_a_running_export_job_ends_without_a_finished_update() {
    let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(1);
    let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
    struct NoopWriter;
    struct WaitingWriterExporter {
        entered: std::sync::mpsc::SyncSender<()>,
        done: std::sync::mpsc::SyncSender<()>,
    }
    impl ExportTargetPort for WaitingWriterExporter {
        fn open_writer(&self, _target: &Path) -> Result<Box<dyn PgnWriter>, ExportGamesError> {
            Ok(Box::new(NoopWriter))
        }

        fn discard(&self, _target: &Path) {}
    }
    impl ExportGamesPort for WaitingWriterExporter {
        fn export_games(&self, job: ExportJob<'_>) -> Result<(), ExportGamesError> {
            self.entered.send(()).unwrap();
            wait_for_cancel(job.cancel);
            self.done.send(()).unwrap();
            Err(ExportGamesError::Cancelled)
        }
    }
    impl PgnWriter for NoopWriter {
        fn write_all(&mut self, _bytes: &[u8]) -> Result<(), ExportGamesError> {
            Ok(())
        }
        fn commit(self: Box<Self>) -> Result<(), ExportGamesError> {
            Ok(())
        }
        fn abort(self: Box<Self>) {}
    }
    let mut flow = flow(Arc::new(WaitingWriterExporter {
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
fn a_file_that_is_no_longer_needed_is_removed() {
    let target = FakeTarget::new();
    let exporter = Arc::new(FakeExporter {
        target: Arc::clone(&target),
        games: vec!["1. e4 *".into()],
        error: None,
        cancel_itself: false,
        writer_error: None,
    });
    let flow = ExportGamesFlow::new(exporter.clone(), exporter);
    target.bytes.lock().unwrap().extend_from_slice(b"1. e4 *");
    flow.discard(Path::new("/tmp/between.pgn"));
    assert!(target.bytes.lock().unwrap().is_empty());
}
