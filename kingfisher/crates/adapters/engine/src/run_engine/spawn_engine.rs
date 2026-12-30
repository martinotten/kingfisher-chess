//! Starts an engine as its own process group or Windows job object.

use std::io;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use kingfisher_app::run_engine::{EngineBinary, EngineError};
#[cfg(unix)]
use process_wrap::tokio::ProcessGroup;
use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
#[cfg(windows)]
use process_wrap::tokio::{CreationFlags, JobObject};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout};

/// The creation flag that keeps a console window hidden on Windows.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The control handle shared with the guard that kills a dropped search.
pub(super) struct ProcessControl {
    child: Mutex<Option<Box<dyn ChildWrapper>>>,
}

impl ProcessControl {
    fn new(child: Box<dyn ChildWrapper>) -> Self {
        Self {
            child: Mutex::new(Some(child)),
        }
    }

    /// Whether this process handle still owns an unreaped child.
    pub(super) fn is_alive(&self) -> bool {
        lock_state(&self.child).is_some()
    }

    /// Takes the child out of the shared slot, if it is still there.
    pub(super) fn take(&self) -> Option<Box<dyn ChildWrapper>> {
        lock_state(&self.child).take()
    }

    /// Kills the whole process tree and reaps it in the background.
    pub(super) fn kill_and_reap_background(&self) {
        let Some(mut child) = self.take() else {
            return;
        };
        drop(child.start_kill());
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                drop(child.wait().await);
            });
        }
    }

    /// Kills the whole process tree and waits until it is gone.
    pub(super) async fn kill_and_reap(&self) {
        let Some(mut child) = self.take() else {
            return;
        };
        drop(child.start_kill());
        drop(child.wait().await);
    }
}

/// One spawned engine process with its protocol pipes.
pub(super) struct SpawnedEngine {
    /// The shared process handle used to kill the whole tree.
    pub(super) control: Arc<ProcessControl>,
    /// The engine's standard input.
    pub(super) stdin: ChildStdin,
    /// The engine's standard output.
    pub(super) stdout: ChildStdout,
    /// The engine's standard error.
    pub(super) stderr: ChildStderr,
}

/// Spawns an engine in its own process group or job object.
pub(super) async fn spawn_engine(binary: &EngineBinary) -> Result<SpawnedEngine, EngineError> {
    let mut command = build_command(binary);
    let mut child = command
        .spawn()
        .map_err(|error| map_spawn_error(&binary.path, &error))?;
    let stdin = child.stdin().take().ok_or(EngineError::NotAnEngine)?;
    let stdout = child.stdout().take().ok_or(EngineError::NotAnEngine)?;
    let stderr = child.stderr().take().ok_or(EngineError::NotAnEngine)?;
    Ok(SpawnedEngine {
        control: Arc::new(ProcessControl::new(child)),
        stdin,
        stdout,
        stderr,
    })
}

fn build_command(binary: &EngineBinary) -> CommandWrap {
    let mut command = CommandWrap::with_new(binary.path.as_os_str(), |command| {
        command.args(&binary.arguments);
        if let Some(working_dir) = binary.working_dir() {
            command.current_dir(working_dir);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
    });
    command.wrap(KillOnDrop);
    #[cfg(unix)]
    command.wrap(ProcessGroup::leader());
    #[cfg(windows)]
    {
        command.wrap(CreationFlags(CREATE_NO_WINDOW));
        command.wrap(JobObject);
    }
    command
}

fn map_spawn_error(path: &Path, error: &io::Error) -> EngineError {
    match error.kind() {
        io::ErrorKind::NotFound => EngineError::NotFound(path.to_path_buf()),
        _ => EngineError::NotExecutable(path.to_path_buf()),
    }
}

/// Locks a mutex and recovers the state after a poisoned lock.
pub(super) fn lock_state<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A timeout used while waiting for a line or an exit.
#[derive(Clone, Copy, Debug)]
pub(super) struct Deadline {
    at: tokio::time::Instant,
}

impl Deadline {
    /// A deadline that expires after `timeout`.
    pub(super) fn after(timeout: Duration) -> Self {
        Self {
            at: tokio::time::Instant::now() + timeout,
        }
    }

    /// Whether the deadline has already passed.
    pub(super) fn expired(self) -> bool {
        tokio::time::Instant::now() >= self.at
    }

    /// The instant the deadline expires.
    pub(super) fn at(self) -> tokio::time::Instant {
        self.at
    }
}
