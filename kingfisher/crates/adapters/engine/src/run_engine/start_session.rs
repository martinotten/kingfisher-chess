//! Performs the UCI handshake on a freshly spawned engine.

use kingfisher_app::run_engine::EngineError;
use kingfisher_app::run_jobs::Cancel;
use tokio::time::timeout_at;

use super::parse_description::apply_description_line;
use super::read_output::LineRead;
use super::run_session::UciEngineSession;
use super::spawn_engine::Deadline;
use super::wait_ready::{WaitFailure, wait_ready};

impl UciEngineSession {
    /// Sends `uci` and `isready` and waits for `uciok` and `readyok`.
    pub(super) async fn start(&mut self, cancel: &Cancel) -> Result<(), EngineError> {
        let deadline = Deadline::after(self.timeouts.handshake);
        self.write_line("uci")
            .await
            .map_err(|_| EngineError::NotAnEngine)?;
        self.receive_uciok(cancel, deadline)
            .await
            .map_err(handshake_error)?;
        self.write_line("isready")
            .await
            .map_err(|_| EngineError::NotAnEngine)?;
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
            if deadline.expired() {
                return Err(WaitFailure::Timeout);
            }
            if cancel.is_cancelled() {
                return Err(WaitFailure::Cancelled);
            }
            let read = match timeout_at(deadline.at(), self.read_output_line()).await {
                Err(_) => return Err(WaitFailure::Timeout),
                Ok(Ok(read)) => read,
                Ok(Err(_)) => return Err(WaitFailure::Io),
            };
            let line = match read {
                LineRead::Line(line) => line,
                LineRead::TooLong => return Err(WaitFailure::TooLong),
                LineRead::Eof => return Err(WaitFailure::Closed),
            };
            let trimmed = line.trim();
            if trimmed == "uciok" {
                return Ok(());
            }
            apply_description_line(trimmed, &mut self.description);
        }
    }
}

fn handshake_error(failure: WaitFailure) -> EngineError {
    match failure {
        WaitFailure::Timeout | WaitFailure::Cancelled => EngineError::Silent,
        WaitFailure::Closed | WaitFailure::TooLong | WaitFailure::Io => EngineError::NotAnEngine,
    }
}
