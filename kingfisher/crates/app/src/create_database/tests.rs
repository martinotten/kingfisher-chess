#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests drive a Tokio job slot; production runtimes belong to desktop"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::{
    CreateDatabaseError, CreateDatabaseFlow, CreateDatabasePort, CreateDatabaseRequest,
    CreatedDatabase,
};

struct FakeCreator {
    result: Result<CreatedDatabase, CreateDatabaseError>,
    cancelled_seen: Arc<AtomicBool>,
}

impl CreateDatabasePort for FakeCreator {
    fn create_database(
        &self,
        request: &CreateDatabaseRequest,
        cancel: &crate::run_jobs::Cancel,
    ) -> Result<CreatedDatabase, CreateDatabaseError> {
        self.cancelled_seen
            .store(cancel.is_cancelled(), Ordering::SeqCst);
        if cancel.is_cancelled() {
            return Err(CreateDatabaseError::Cancelled);
        }
        self.result.clone().map(|mut created| {
            created.path = request.target.clone();
            created.title = request.title.clone();
            created.description = request.description.clone();
            created
        })
    }
}

fn wait_for_cancel(cancel: &crate::run_jobs::Cancel) {
    while !cancel.is_cancelled() {
        std::thread::yield_now();
    }
}

fn request() -> CreateDatabaseRequest {
    CreateDatabaseRequest {
        target: "/tmp/games.duckdb".into(),
        title: "Games".into(),
        description: "Test".into(),
    }
}

fn created() -> CreatedDatabase {
    CreatedDatabase {
        path: "/tmp/games.duckdb".into(),
        title: "Games".into(),
        description: "Test".into(),
    }
}

async fn next<T>(updates: &mut crate::run_jobs::Updates<T>) -> Option<T> {
    tokio::time::timeout(Duration::from_secs(1), updates.next())
        .await
        .expect("updates timed out")
}

#[tokio::test]
async fn a_valid_request_reports_the_created_database() {
    let seen = Arc::new(AtomicBool::new(false));
    let mut flow = CreateDatabaseFlow::new(Arc::new(FakeCreator {
        result: Ok(created()),
        cancelled_seen: Arc::clone(&seen),
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("request valid");
    assert_eq!(next(&mut updates).await, Some(Ok(created())));
    assert_eq!(next(&mut updates).await, None);
    assert_eq!(updates.end(), Some(crate::run_jobs::JobEnd::Completed));
    assert!(!seen.load(Ordering::SeqCst));
    assert!(!flow.is_running());
}

#[tokio::test]
async fn port_errors_arrive_as_a_result() {
    let mut flow = CreateDatabaseFlow::new(Arc::new(FakeCreator {
        result: Err(CreateDatabaseError::AlreadyExists(
            "/tmp/games.duckdb".into(),
        )),
        cancelled_seen: Arc::new(AtomicBool::new(false)),
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("request valid");
    assert_eq!(
        next(&mut updates).await,
        Some(Err(CreateDatabaseError::AlreadyExists(
            "/tmp/games.duckdb".into()
        )))
    );
    assert_eq!(next(&mut updates).await, None);
}

#[tokio::test]
async fn an_invalid_target_never_starts_a_job() {
    let mut flow = CreateDatabaseFlow::new(Arc::new(FakeCreator {
        result: Ok(created()),
        cancelled_seen: Arc::new(AtomicBool::new(false)),
    }));
    let mut invalid = request();
    invalid.target = std::path::PathBuf::new();
    assert_eq!(
        flow.start(&tokio::runtime::Handle::current(), invalid)
            .err(),
        Some(CreateDatabaseError::InvalidTarget)
    );
    assert!(!flow.is_running());
}

#[tokio::test]
async fn reserved_and_invalid_file_names_are_refused_before_work() {
    let mut flow = CreateDatabaseFlow::new(Arc::new(FakeCreator {
        result: Ok(created()),
        cancelled_seen: Arc::new(AtomicBool::new(false)),
    }));
    for target in [
        std::path::PathBuf::from("/tmp/CON.duckdb"),
        std::path::PathBuf::from("/tmp/CON.txt"),
        std::path::PathBuf::from("/tmp/a?b.duckdb"),
        std::path::PathBuf::from(format!("/tmp/{}.duckdb", "x".repeat(250))),
    ] {
        let mut invalid = request();
        invalid.target = target;
        assert_eq!(
            flow.start(&tokio::runtime::Handle::current(), invalid)
                .err(),
            Some(CreateDatabaseError::InvalidTarget)
        );
        assert!(!flow.is_running());
    }
}

#[tokio::test]
async fn cancelling_a_create_job_ends_without_a_result() {
    let (entered_tx, entered_rx) = std::sync::mpsc::sync_channel(1);
    let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
    struct WaitingCreator {
        entered: std::sync::mpsc::SyncSender<()>,
        done: std::sync::mpsc::SyncSender<()>,
    }
    impl CreateDatabasePort for WaitingCreator {
        fn create_database(
            &self,
            _request: &CreateDatabaseRequest,
            cancel: &crate::run_jobs::Cancel,
        ) -> Result<CreatedDatabase, CreateDatabaseError> {
            self.entered.send(()).unwrap();
            wait_for_cancel(cancel);
            self.done.send(()).unwrap();
            Err(CreateDatabaseError::Cancelled)
        }
    }
    let mut flow = CreateDatabaseFlow::new(Arc::new(WaitingCreator {
        entered: entered_tx,
        done: done_tx,
    }));
    let mut updates = flow
        .start(&tokio::runtime::Handle::current(), request())
        .expect("request valid");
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
        CreateDatabaseError::InvalidTarget.to_string(),
        CreateDatabaseError::AlreadyExists("/tmp/a".into()).to_string(),
        CreateDatabaseError::MissingFolder("/tmp/d".into()).to_string(),
        CreateDatabaseError::ReadOnlyFolder("/tmp/r".into()).to_string(),
        CreateDatabaseError::DiskFull("/tmp/f".into()).to_string(),
        CreateDatabaseError::Cancelled.to_string(),
        CreateDatabaseError::Failed.to_string(),
    ];
    assert!(messages[0].contains("not valid"));
    assert!(messages[1].contains("/tmp/a"));
    assert!(messages[2].contains("/tmp/d"));
    assert!(messages[3].contains("/tmp/r"));
    assert!(messages[4].contains("/tmp/f"));
    assert!(messages[5].contains("cancelled"));
    assert!(messages[6].contains("could not be created"));
}
