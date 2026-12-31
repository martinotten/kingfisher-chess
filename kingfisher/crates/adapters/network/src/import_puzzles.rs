//! Network adapter that downloads the puzzle list of Lichess.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::Path;

use futures_util::future::BoxFuture;
use kingfisher_app::allow_network::RequestError;
use kingfisher_app::import_puzzles::{ImportPuzzlesError, ListDownload, ListJob, PuzzleListPort};

use crate::allow_network::{HttpClient, Request};

#[cfg(test)]
mod tests;

const LIST_URL: &str = "https://database.lichess.org/lichess_db_puzzle.csv.zst";

/// Far above the 300 MB of 2026, but no server can fill the disk.
const MAX_LIST_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Puzzle list transport backed by the shared HTTP client.
pub struct PuzzleListClient {
    http: HttpClient,
}

impl PuzzleListClient {
    /// Creates a puzzle list client using `http`.
    pub fn new(http: HttpClient) -> Self {
        Self { http }
    }
}

impl PuzzleListPort for PuzzleListClient {
    fn download(&self, job: ListJob) -> BoxFuture<'static, Result<(), ImportPuzzlesError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let file =
                File::create(&job.target).map_err(|error| file_error(&job.target, &error))?;
            let result = receive_list(&http, &job, file).await;
            if result.is_err() {
                delete(&job.target);
            }
            result
        })
    }

    fn discard(&self, list: &Path) {
        delete(list);
    }
}

async fn receive_list(
    http: &HttpClient,
    job: &ListJob,
    mut file: File,
) -> Result<(), ImportPuzzlesError> {
    let request = Request::get(LIST_URL).max_bytes(MAX_LIST_BYTES);
    let mut write_error = None;
    let received = http
        .stream(request, &job.cancel, &mut |progress, chunk| {
            file.write_all(chunk).map_err(|error| {
                write_error = Some(file_error(&job.target, &error));
                RequestError::Cancelled
            })?;
            (job.on_progress)(ListDownload {
                received: progress.received,
                total: progress.total,
            });
            Ok(())
        })
        .await;
    match write_error {
        Some(error) => Err(error),
        None => received.map_err(ImportPuzzlesError::from),
    }
}

/// A list that cannot be deleted stays behind and is replaced by the next download.
fn delete(list: &Path) {
    let _removed = fs::remove_file(list);
}

fn file_error(list: &Path, error: &io::Error) -> ImportPuzzlesError {
    let folder = || list.parent().unwrap_or(list).to_path_buf();
    match error.kind() {
        io::ErrorKind::NotFound => ImportPuzzlesError::MissingFolder(folder()),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            ImportPuzzlesError::ReadOnlyFolder(folder())
        }
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            ImportPuzzlesError::DiskFull(folder())
        }
        _ => ImportPuzzlesError::DatabaseFailed(error.to_string()),
    }
}
