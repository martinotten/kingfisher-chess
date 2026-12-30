//! Shared state of one running UCI session.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use kingfisher_app::run_engine::{EngineDescription, EngineError, EngineLog, EngineLogDirection};
use kingfisher_app::run_jobs::Cancel;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::task::JoinHandle;
use tokio::time::timeout_at;

use super::launch_engine::EngineTimeouts;
use super::read_output::{LineRead, LineReader, OutputTail};
use super::spawn_engine::{Deadline, ProcessControl};
use super::wait_ready::WaitFailure;

/// Why writing a command to the engine failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WriteFailure {
    /// The write did not finish before the deadline.
    Timeout,
    /// Standard input is closed or broken.
    Io,
}

/// One live UCI engine process and its protocol streams.
pub(super) struct UciEngineSession {
    pub(super) description: EngineDescription,
    pub(super) stdin: Option<ChildStdin>,
    pub(super) stdout: LineReader<ChildStdout>,
    pub(super) control: Arc<ProcessControl>,
    pub(super) output: OutputTail,
    pub(super) log: EngineLog,
    pub(super) stderr_task: Option<JoinHandle<()>>,
    pub(super) timeouts: EngineTimeouts,
}

impl UciEngineSession {
    /// Returns the description parsed during the handshake.
    pub(super) fn description(&self) -> &EngineDescription {
        &self.description
    }

    /// Returns a clonable handle to this session's bounded log.
    pub(super) fn log_handle(&self) -> EngineLog {
        self.log.clone()
    }

    /// Sends one command line with a deadline and records it in the log.
    pub(super) async fn write_line(&mut self, line: &str) -> Result<(), WriteFailure> {
        self.log.record(EngineLogDirection::Sent, line);
        let write = write_command(self.stdin.as_mut(), line);
        match tokio::time::timeout(self.timeouts.stop, write).await {
            Err(_) => Err(WriteFailure::Timeout),
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err(WriteFailure::Io),
        }
    }

    /// Waits for the next engine line within the deadline, cancelling promptly.
    pub(super) async fn next_line(
        &mut self,
        deadline: Deadline,
        cancel: Option<&Cancel>,
    ) -> Result<String, WaitFailure> {
        if cancel.is_some_and(Cancel::is_cancelled) {
            return Err(WaitFailure::Cancelled);
        }
        if deadline.expired() {
            return Err(WaitFailure::Timeout);
        }
        let wait_cancel = wait_for_cancel(cancel);
        tokio::pin!(wait_cancel);
        let read = tokio::select! {
            biased;
            () = &mut wait_cancel => return Err(WaitFailure::Cancelled),
            result = timeout_at(deadline.at(), self.read_output_line()) => result,
        };
        match read {
            Err(_) => Err(WaitFailure::Timeout),
            Ok(Err(_)) => Err(WaitFailure::Io),
            Ok(Ok(LineRead::Line(line))) => Ok(line),
            Ok(Ok(LineRead::TooLong)) => Err(WaitFailure::TooLong),
            Ok(Ok(LineRead::Eof)) => Err(WaitFailure::Closed),
        }
    }

    /// Reads one bounded line from stdout and records it in log and tail.
    pub(super) async fn read_output_line(&mut self) -> io::Result<LineRead> {
        read_logged_line(&mut self.stdout, &self.log, &self.output).await
    }

    /// Whether the process handle still owns a child.
    pub(super) fn ensure_alive(&self) -> Result<(), EngineError> {
        if self.control.is_alive() {
            Ok(())
        } else {
            Err(self.crashed())
        }
    }

    /// Builds a crash error from the last recorded engine output.
    pub(super) fn crashed(&self) -> EngineError {
        let (stderr, stdout) = self.output.snapshot();
        EngineError::Crashed { stderr, stdout }
    }

    /// Kills the process tree, closes stdin and drains the stderr task.
    pub(super) async fn terminate(&mut self) {
        self.stdin.take();
        self.control.kill_and_reap().await;
        finish_stderr_task(self.stderr_task.take(), self.timeouts.close).await;
    }

    /// Maps a failed wait after killing the process.
    pub(super) async fn fail_wait(&mut self, failure: WaitFailure) -> EngineError {
        self.terminate().await;
        match failure {
            WaitFailure::Timeout => EngineError::Silent,
            WaitFailure::Cancelled => EngineError::Cancelled,
            WaitFailure::Closed | WaitFailure::TooLong | WaitFailure::Io => self.crashed(),
        }
    }

    /// Writes one line, turning a timeout into `Silent` and an I/O error into a crash.
    pub(super) async fn write_checked(&mut self, line: &str) -> Result<(), EngineError> {
        match self.write_line(line).await {
            Ok(()) => Ok(()),
            Err(WriteFailure::Timeout) => {
                self.terminate().await;
                Err(EngineError::Silent)
            }
            Err(WriteFailure::Io) => Err(self.fail_crash().await),
        }
    }

    /// Kills a dead process and reports it as crashed.
    pub(super) async fn fail_crash(&mut self) -> EngineError {
        self.terminate().await;
        self.crashed()
    }
}

async fn wait_for_cancel(cancel: Option<&Cancel>) {
    match cancel {
        Some(cancel) => cancel.cancelled().await,
        None => std::future::pending::<()>().await,
    }
}

pub(super) async fn write_command<W: AsyncWrite + Unpin>(
    stdin: Option<&mut W>,
    line: &str,
) -> io::Result<()> {
    let Some(stdin) = stdin else {
        return Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "engine stdin is closed",
        ));
    };
    let mut command = String::with_capacity(line.len().saturating_add(1));
    command.push_str(line);
    command.push('\n');
    stdin.write_all(command.as_bytes()).await?;
    stdin.flush().await
}

pub(super) async fn read_logged_line<R: AsyncRead + Unpin>(
    reader: &mut LineReader<R>,
    log: &EngineLog,
    output: &OutputTail,
) -> io::Result<LineRead> {
    let read = reader.next_line().await?;
    if let LineRead::Line(line) = &read {
        log.record(EngineLogDirection::Received, line.as_str());
        output.push_stdout(line.clone());
    }
    Ok(read)
}

/// Awaits a stderr draining task briefly and aborts it when it does not finish.
pub(super) async fn finish_stderr_task(mut task: Option<JoinHandle<()>>, timeout: Duration) {
    let Some(handle) = task.as_mut() else {
        return;
    };
    if tokio::time::timeout(timeout, &mut *handle).await.is_err() {
        handle.abort();
    }
}
