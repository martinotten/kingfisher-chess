//! Performs the UCI handshake on a freshly spawned engine.

use kingfisher_app::run_engine::EngineError;
use kingfisher_app::run_jobs::Cancel;

use super::parse_description::apply_description_line;
use super::run_session::{UciEngineSession, WriteFailure};
use super::spawn_engine::Deadline;
use super::wait_ready::{WaitFailure, wait_ready};

impl UciEngineSession {
    /// Sends `uci` and `isready` and waits for `uciok` and `readyok`.
    pub(super) async fn start(&mut self, cancel: &Cancel) -> Result<(), EngineError> {
        let deadline = Deadline::after(self.timeouts.handshake);
        self.write_line("uci").await.map_err(write_error)?;
        self.receive_uciok(cancel, deadline)
            .await
            .map_err(handshake_error)?;
        self.write_line("isready").await.map_err(write_error)?;
        wait_ready(self, Some(cancel), deadline)
            .await
            .map_err(handshake_error)
    }

    async fn receive_uciok(
        &mut self,
        cancel: &Cancel,
        deadline: Deadline,
    ) -> Result<(), WaitFailure> {
        loop {
            let line = self.next_line(deadline, Some(cancel)).await?;
            let trimmed = line.trim();
            if trimmed == "uciok" {
                return Ok(());
            }
            apply_description_line(trimmed, &mut self.description);
        }
    }
}

fn write_error(failure: WriteFailure) -> EngineError {
    match failure {
        WriteFailure::Timeout => EngineError::Silent,
        WriteFailure::Io => EngineError::NotAnEngine,
    }
}

fn handshake_error(failure: WaitFailure) -> EngineError {
    match failure {
        WaitFailure::Cancelled => EngineError::Cancelled,
        WaitFailure::Timeout => EngineError::Silent,
        WaitFailure::Closed | WaitFailure::TooLong | WaitFailure::Io => EngineError::NotAnEngine,
    }
}
