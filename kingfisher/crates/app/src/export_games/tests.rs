#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests drive a Tokio job slot; production runtimes belong to desktop"
)]

use std::path::Path;
use std::sync::{Arc, Mutex};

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

fn finished(flow: &ExportGamesFlow) -> Result<ExportSummary, ExportGamesError> {
    flow.run(&request(), &crate::run_jobs::Cancel::new(), &mut |_| {})
}

#[test]
fn games_are_written_committed_and_summarised() {
    let target = FakeTarget::new();
    let flow = flow(exporter(&target, vec!["1. e4 *\n\n", "1. d4 *\n\n"]));
    let mut updates = Vec::new();
    let summary = flow.run(&request(), &crate::run_jobs::Cancel::new(), &mut |update| {
        updates.push(update);
    });
    assert_eq!(
        summary,
        Ok(ExportSummary {
            games: 2,
            bytes: 18
        })
    );
    assert_eq!(
        updates.last(),
        Some(&ExportUpdate::Progress(ExportProgress {
            games: 2,
            bytes: 18
        }))
    );
    assert_eq!(&*target.bytes.lock().unwrap(), b"1. e4 *\n\n1. d4 *\n\n");
    assert!(*target.committed.lock().unwrap());
    assert!(!*target.aborted.lock().unwrap());
}

#[test]
fn a_streaming_error_aborts_the_temporary_file() {
    let target = FakeTarget::new();
    let mut fake = FakeExporter {
        target: Arc::clone(&target),
        games: vec!["1. e4 *\n\n".to_owned()],
        error: Some(ExportGamesError::Failed("detail".into())),
        cancel_itself: false,
        writer_error: None,
    };
    fake.error = Some(ExportGamesError::Failed("detail".into()));
    let flow = flow(Arc::new(fake));
    assert_eq!(
        finished(&flow),
        Err(ExportGamesError::Failed("detail".into()))
    );
    assert!(*target.aborted.lock().unwrap());
    assert!(!*target.committed.lock().unwrap());
}

#[test]
fn cancelling_during_streaming_aborts_instead_of_committing() {
    let target = FakeTarget::new();
    let fake = FakeExporter {
        target: Arc::clone(&target),
        games: vec!["1. e4 *\n\n".to_owned()],
        error: None,
        cancel_itself: true,
        writer_error: None,
    };
    let flow = flow(Arc::new(fake));
    assert_eq!(finished(&flow), Err(ExportGamesError::Cancelled));
    assert!(*target.aborted.lock().unwrap());
    assert!(!*target.committed.lock().unwrap());
}

#[test]
fn a_writer_open_error_is_reported_without_writing() {
    let target = FakeTarget::new();
    let fake = FakeExporter {
        target: Arc::clone(&target),
        games: Vec::new(),
        error: None,
        cancel_itself: false,
        writer_error: Some(ExportGamesError::TargetReadOnly("/tmp/out.pgn".into())),
    };
    let flow = flow(Arc::new(fake));
    assert_eq!(
        finished(&flow),
        Err(ExportGamesError::TargetReadOnly("/tmp/out.pgn".into()))
    );
    assert!(!*target.committed.lock().unwrap());
    assert!(!*target.aborted.lock().unwrap());
}

#[test]
fn a_commit_error_is_reported() {
    let target = FakeTarget::new();
    let flow = flow(Arc::new(CommitFailingExporter {
        target: Arc::clone(&target),
    }));
    assert_eq!(
        finished(&flow),
        Err(ExportGamesError::DiskFull("/tmp/out.pgn".into()))
    );
}

#[test]
fn invalid_requests_never_start_work() {
    let target = FakeTarget::new();
    let flow = flow(exporter(&target, Vec::new()));
    let cancel = crate::run_jobs::Cancel::new();
    let mut bad_database = request();
    bad_database.database = std::path::PathBuf::new();
    assert_eq!(
        flow.run(&bad_database, &cancel, &mut |_| {}),
        Err(ExportGamesError::InvalidTarget)
    );
    let mut bad_target = request();
    bad_target.target = std::path::PathBuf::new();
    assert_eq!(
        flow.run(&bad_target, &cancel, &mut |_| {}),
        Err(ExportGamesError::InvalidTarget)
    );
}

#[test]
fn a_pre_cancelled_job_returns_cancelled_without_opening_a_writer() {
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
    let flow = flow(Arc::new(CancelBeforeExport(Arc::clone(&target))));
    assert_eq!(finished(&flow), Err(ExportGamesError::Cancelled));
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
