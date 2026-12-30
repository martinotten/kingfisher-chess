//! Export selected or all database games as a PGN file.

mod describe_request;
mod error;
mod port;
mod report_update;

use std::path::Path;
use std::sync::Arc;

use tokio::runtime::Handle;

use crate::run_jobs::{JobSlot, Updates};

pub use describe_request::{ExportProgress, ExportRequest, ExportSelection, ExportSummary, GameId};
pub use error::ExportGamesError;
pub use port::{ExportGamesPort, ExportJob, ExportQuery, PgnWriter};
pub use report_update::ExportUpdate;

/// Starts export jobs and owns their state.
pub struct ExportGamesFlow {
    port: Arc<dyn ExportGamesPort>,
    slot: JobSlot<ExportUpdate>,
}

impl ExportGamesFlow {
    /// Creates a flow over `port`.
    pub fn new(port: Arc<dyn ExportGamesPort>) -> Self {
        Self {
            port,
            slot: JobSlot::new(),
        }
    }

    /// Checks `request` and starts exporting in a blocking job.
    ///
    /// # Errors
    ///
    /// Returns an error without starting work when the request is invalid.
    pub fn start(
        &mut self,
        runtime: &Handle,
        request: ExportRequest,
    ) -> Result<Updates<ExportUpdate>, ExportGamesError> {
        validate_request(&request)?;
        let port = Arc::clone(&self.port);
        Ok(self.slot.start_blocking(runtime, move |cancel, reporter| {
            let result = run_export(port.as_ref(), &request, &cancel, &reporter);
            reporter.report(ExportUpdate::Finished(result));
        }))
    }

    /// Cancels the running job, if any.
    pub fn cancel(&mut self) {
        self.slot.cancel();
    }

    /// Whether an export job is running.
    pub fn is_running(&self) -> bool {
        self.slot.is_running()
    }
}

fn validate_request(request: &ExportRequest) -> Result<(), ExportGamesError> {
    if valid_file_name(&request.database) && valid_file_name(&request.target) {
        Ok(())
    } else {
        Err(ExportGamesError::InvalidTarget)
    }
}

fn valid_file_name(path: &Path) -> bool {
    path.file_name().is_some_and(|name| !name.is_empty())
}

fn run_export(
    port: &dyn ExportGamesPort,
    request: &ExportRequest,
    cancel: &crate::run_jobs::Cancel,
    reporter: &crate::run_jobs::Reporter<ExportUpdate>,
) -> Result<ExportSummary, ExportGamesError> {
    if cancel.is_cancelled() {
        return Err(ExportGamesError::Cancelled);
    }
    let mut writer = port.open_writer(&request.target)?;
    let query = ExportQuery {
        database: request.database.clone(),
        selection: request.selection.clone(),
    };
    let (written, progress) = {
        let mut sink = ExportSink {
            writer: writer.as_mut(),
            progress: ExportProgress::default(),
            cancel,
            reporter,
        };
        let written = stream_games(port, &query, &mut sink);
        (written, sink.progress)
    };
    let result = written.map(|()| progress);
    match result {
        Ok(_) if cancel.is_cancelled() => {
            writer.abort();
            Err(ExportGamesError::Cancelled)
        }
        Ok(progress) => writer.commit().map(|()| ExportSummary {
            games: progress.games,
            bytes: progress.bytes,
        }),
        Err(error) => {
            writer.abort();
            Err(error)
        }
    }
}

struct ExportSink<'a> {
    writer: &'a mut dyn PgnWriter,
    progress: ExportProgress,
    cancel: &'a crate::run_jobs::Cancel,
    reporter: &'a crate::run_jobs::Reporter<ExportUpdate>,
}

impl ExportSink<'_> {
    fn write(&mut self, pgn: &str) -> Result<(), ExportGamesError> {
        if self.cancel.is_cancelled() {
            return Err(ExportGamesError::Cancelled);
        }
        self.writer.write_all(pgn.as_bytes())?;
        self.progress.games = self.progress.games.saturating_add(1);
        self.progress.bytes = self.progress.bytes.saturating_add(pgn.len() as u64);
        self.reporter
            .report_latest(ExportUpdate::Progress(self.progress));
        Ok(())
    }
}

fn stream_games(
    port: &dyn ExportGamesPort,
    query: &ExportQuery,
    sink: &mut ExportSink<'_>,
) -> Result<(), ExportGamesError> {
    let cancel = sink.cancel;
    let mut write_game = |pgn: &str| sink.write(pgn);
    port.export_games(ExportJob {
        query,
        cancel,
        write_game: &mut write_game,
    })
}

#[cfg(test)]
mod tests;
