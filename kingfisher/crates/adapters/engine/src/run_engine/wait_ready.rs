//! Waits for protocol barriers such as `readyok`.

use kingfisher_app::run_jobs::Cancel;
use tokio::time::timeout_at;

use super::read_output::LineRead;
use super::run_session::UciEngineSession;
use super::spawn_engine::Deadline;

/// Why a protocol barrier did not complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WaitFailure {
    /// The deadline passed.
    Timeout,
    /// The caller cancelled the operation.
    Cancelled,
    /// The engine closed stdout.
    Closed,
    /// The engine sent an oversized line.
    TooLong,
    /// Reading stdout failed.
    Io,
}

/// Reads and discards lines until `readyok`, bounded by the deadline.
pub(super) async fn wait_ready(
    session: &mut UciEngineSession,
    cancel: Option<&Cancel>,
    deadline: Deadline,
) -> Result<(), WaitFailure> {
    loop {
        if deadline.expired() {
            return Err(WaitFailure::Timeout);
        }
        if cancel.is_some_and(Cancel::is_cancelled) {
            return Err(WaitFailure::Cancelled);
        }
        let read = match timeout_at(deadline.at(), session.read_output_line()).await {
            Err(_) => return Err(WaitFailure::Timeout),
            Ok(Ok(read)) => read,
            Ok(Err(_)) => return Err(WaitFailure::Io),
        };
        match read {
            LineRead::Line(line) if line.trim() == "readyok" => return Ok(()),
            LineRead::Line(_) => {}
            LineRead::TooLong => return Err(WaitFailure::TooLong),
            LineRead::Eof => return Err(WaitFailure::Closed),
        }
    }
}
