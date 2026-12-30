//! Waits for protocol barriers such as `readyok`.

use kingfisher_app::run_jobs::Cancel;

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
        let line = session.next_line(deadline, cancel).await?;
        if line.trim() == "readyok" {
            return Ok(());
        }
    }
}
