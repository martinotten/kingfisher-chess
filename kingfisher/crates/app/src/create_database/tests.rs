use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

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

#[test]
fn a_valid_request_reports_the_created_database() {
    let seen = Arc::new(AtomicBool::new(false));
    let flow = CreateDatabaseFlow::new(Arc::new(FakeCreator {
        result: Ok(created()),
        cancelled_seen: Arc::clone(&seen),
    }));
    let cancel = crate::run_jobs::Cancel::new();
    assert_eq!(flow.run(&request(), &cancel), Ok(created()));
    assert!(!seen.load(Ordering::SeqCst));
    cancel.cancel();
    let stopped = flow.run(&request(), &cancel);
    assert_eq!(stopped, Err(CreateDatabaseError::Cancelled));
}

#[test]
fn port_errors_arrive_as_a_result() {
    let flow = CreateDatabaseFlow::new(Arc::new(FakeCreator {
        result: Err(CreateDatabaseError::AlreadyExists(
            "/tmp/games.duckdb".into(),
        )),
        cancelled_seen: Arc::new(AtomicBool::new(false)),
    }));
    assert_eq!(
        flow.run(&request(), &crate::run_jobs::Cancel::new()),
        Err(CreateDatabaseError::AlreadyExists(
            "/tmp/games.duckdb".into()
        ))
    );
}

#[test]
fn an_invalid_target_never_starts_work() {
    let flow = CreateDatabaseFlow::new(Arc::new(FakeCreator {
        result: Ok(created()),
        cancelled_seen: Arc::new(AtomicBool::new(false)),
    }));
    let mut invalid = request();
    invalid.target = std::path::PathBuf::new();
    assert_eq!(
        flow.run(&invalid, &crate::run_jobs::Cancel::new()),
        Err(CreateDatabaseError::InvalidTarget)
    );
}

#[test]
fn reserved_and_invalid_file_names_are_refused_before_work() {
    let flow = CreateDatabaseFlow::new(Arc::new(FakeCreator {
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
            flow.run(&invalid, &crate::run_jobs::Cancel::new()),
            Err(CreateDatabaseError::InvalidTarget)
        );
    }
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
