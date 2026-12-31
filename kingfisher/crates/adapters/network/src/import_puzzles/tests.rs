#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run the client against a local server"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::run_jobs::Cancel;
use tempfile::{TempDir, tempdir};

use super::*;
use crate::allow_network::tests::{Reply, TestServer};

struct Folder {
    dir: TempDir,
    seen: Arc<Mutex<Vec<ListDownload>>>,
}

impl Folder {
    fn new() -> Self {
        Self {
            dir: tempdir().unwrap(),
            seen: Arc::default(),
        }
    }

    fn list(&self) -> PathBuf {
        self.dir.path().join("list.csv.zst")
    }

    fn job(&self, target: PathBuf) -> ListJob {
        let seen = Arc::clone(&self.seen);
        ListJob {
            target,
            cancel: Cancel::new(),
            on_progress: Arc::new(move |progress| seen.lock().unwrap().push(progress)),
        }
    }

    fn files(&self) -> usize {
        fs::read_dir(self.dir.path()).unwrap().count()
    }
}

async fn client(
    reply: impl Fn() -> Reply + Send + Sync + 'static,
) -> (TestServer, PuzzleListClient) {
    let server = TestServer::start(move |_, _| reply()).await;
    let client = PuzzleListClient::new(server.client(NetworkPermission::default()));
    (server, client)
}

#[tokio::test]
async fn the_list_replaces_an_older_one_and_reports_how_much_arrived() {
    let folder = Folder::new();
    fs::write(folder.list(), "a longer list from an interrupted run").unwrap();
    let (server, client) = client(|| Reply::ok("PuzzleId")).await;
    client.download(folder.job(folder.list())).await.unwrap();
    assert_eq!(fs::read(folder.list()).unwrap(), b"PuzzleId");
    assert_eq!(server.requests()[0].path, "/lichess_db_puzzle.csv.zst");
    let whole = ListDownload {
        received: 8,
        total: Some(8),
    };
    assert_eq!(folder.seen.lock().unwrap().last(), Some(&whole));
    client.discard(&folder.list());
    client.discard(&folder.list());
    assert_eq!(folder.files(), 0);
}

#[tokio::test]
async fn a_failing_server_leaves_no_list_behind() {
    let folder = Folder::new();
    let (_server, client) = client(|| Reply::status(503)).await;
    let result = client.download(folder.job(folder.list())).await;
    let refused = ImportPuzzlesError::Download(RequestError::Status(503));
    assert_eq!(result, Err(refused));
    assert_eq!(folder.files(), 0);
}

#[tokio::test]
async fn a_cancelled_download_ends_at_once_and_leaves_no_list_behind() {
    let folder = Folder::new();
    let chunks = || vec![b"one".to_vec(), b"two".to_vec()];
    let (_server, client) = client(move || Reply::chunks(chunks(), Duration::from_secs(60))).await;
    let mut job = folder.job(folder.list());
    let cancel = job.cancel.clone();
    job.on_progress = Arc::new(move |_| cancel.cancel());
    assert_eq!(
        client.download(job).await,
        Err(ImportPuzzlesError::Cancelled)
    );
    assert_eq!(folder.files(), 0);
}

#[tokio::test]
async fn a_missing_folder_is_named_before_the_server_is_asked() {
    let folder = Folder::new();
    let (server, client) = client(|| Reply::ok("PuzzleId")).await;
    let missing = folder.dir.path().join("gone");
    let result = client
        .download(folder.job(missing.join("list.csv.zst")))
        .await;
    assert_eq!(result, Err(ImportPuzzlesError::MissingFolder(missing)));
    assert_eq!(server.connections(), 0);
}

/// `/dev/full` refuses every write as a full disk does.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_full_disk_is_told_apart_from_a_cancelled_download() {
    let folder = Folder::new();
    let link = folder.list();
    std::os::unix::fs::symlink("/dev/full", &link).unwrap();
    let (_server, client) = client(|| Reply::ok("PuzzleId")).await;
    let result = client.download(folder.job(link)).await;
    let full = ImportPuzzlesError::DiskFull(folder.dir.path().to_path_buf());
    assert_eq!(result, Err(full));
    assert!(folder.seen.lock().unwrap().is_empty());
    assert_eq!(folder.files(), 0);
}

#[test]
fn file_errors_name_the_folder_and_what_is_wrong_with_it() {
    let list = Path::new("/puzzles/list.csv.zst");
    let folder = || PathBuf::from("/puzzles");
    let error = |kind: io::ErrorKind| file_error(list, &io::Error::from(kind));
    let read_only = ImportPuzzlesError::ReadOnlyFolder(folder());
    assert_eq!(error(io::ErrorKind::PermissionDenied), read_only);
    assert_eq!(error(io::ErrorKind::ReadOnlyFilesystem), read_only);
    let full = ImportPuzzlesError::DiskFull(folder());
    assert_eq!(error(io::ErrorKind::StorageFull), full);
    assert_eq!(error(io::ErrorKind::QuotaExceeded), full);
    assert!(matches!(
        error(io::ErrorKind::IsADirectory),
        ImportPuzzlesError::DatabaseFailed(_)
    ));
}
