//! Shared state of one running UCI session.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use kingfisher_app::run_engine::{EngineDescription, EngineError, EngineLog, EngineLogDirection};
use tokio::io::{AsyncBufRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::task::JoinHandle;

use super::launch_engine::EngineTimeouts;
use super::read_output::{LineRead, MAX_LINE_BYTES, OutputTail, read_line_capped};
use super::spawn_engine::ProcessControl;
use super::wait_ready::WaitFailure;

/// One live UCI engine process and its protocol streams.
pub(super) struct UciEngineSession {
    pub(super) description: EngineDescription,
    pub(super) stdin: Option<ChildStdin>,
    pub(super) stdout: BufReader<ChildStdout>,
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

    /// Sends one command line and records it in the log.
    pub(super) async fn write_line(&mut self, line: &str) -> io::Result<()> {
        self.log.record(EngineLogDirection::Sent, line);
        write_command(self.stdin.as_mut(), line).await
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
            WaitFailure::Timeout | WaitFailure::Cancelled => EngineError::Silent,
            WaitFailure::Closed | WaitFailure::TooLong | WaitFailure::Io => self.crashed(),
        }
    }

    /// Writes one line and turns a write failure into a crash report.
    pub(super) async fn write_or_crash(&mut self, line: &str) -> Result<(), EngineError> {
        if self.write_line(line).await.is_err() {
            return Err(self.fail_crash().await);
        }
        Ok(())
    }

    /// Kills a dead process and reports it as crashed.
    pub(super) async fn fail_crash(&mut self) -> EngineError {
        self.terminate().await;
        self.crashed()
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

pub(super) async fn read_logged_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    log: &EngineLog,
    output: &OutputTail,
) -> io::Result<LineRead> {
    let read = read_line_capped(reader, MAX_LINE_BYTES).await?;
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
