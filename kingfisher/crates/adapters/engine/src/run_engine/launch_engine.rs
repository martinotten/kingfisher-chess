//! The concrete launcher that spawns scriptable UCI engine processes.

use std::time::Duration;

use futures_util::future::BoxFuture;
use kingfisher_app::run_engine::{
    EngineBinary, EngineError, EngineLauncher, EngineLog, EngineSession,
};
use kingfisher_app::run_jobs::Cancel;

use super::read_output::{LineOverflow, LineReader, MAX_LINE_BYTES, OutputTail, spawn_stderr_task};
use super::run_session::UciEngineSession;
use super::spawn_engine::spawn_engine;

const LOG_CAPACITY: usize = 200;

/// How long the adapter waits for engine answers and exits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineTimeouts {
    /// Time for the UCI handshake.
    pub handshake: Duration,
    /// Time for `readyok` after options and before a search.
    pub ready: Duration,
    /// Time to wait for `bestmove` after sending `stop`, and for every write.
    pub stop: Duration,
    /// Time to wait for an engine to exit while closing.
    pub close: Duration,
}

impl Default for EngineTimeouts {
    fn default() -> Self {
        Self {
            handshake: Duration::from_secs(5),
            ready: Duration::from_secs(60),
            stop: Duration::from_secs(2),
            close: Duration::from_millis(500),
        }
    }
}

/// Launches UCI engines as managed process trees.
#[derive(Clone, Debug, Default)]
pub struct UciEngineLauncher {
    timeouts: EngineTimeouts,
}

impl UciEngineLauncher {
    /// Creates a launcher with the default timeouts.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a launcher with the given timeouts.
    pub fn with_timeouts(timeouts: EngineTimeouts) -> Self {
        Self { timeouts }
    }
}

impl EngineLauncher for UciEngineLauncher {
    fn launch(
        &self,
        engine: EngineBinary,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
        let timeouts = self.timeouts;
        Box::pin(async move { launch_engine(engine, cancel, timeouts).await })
    }
}

async fn launch_engine(
    engine: EngineBinary,
    cancel: Cancel,
    timeouts: EngineTimeouts,
) -> Result<Box<dyn EngineSession>, EngineError> {
    let spawned = spawn_engine(&engine).await?;
    let log = EngineLog::new(LOG_CAPACITY);
    let output = OutputTail::new();
    let stderr_task = spawn_stderr_task(spawned.stderr, log.clone(), output.clone());
    let mut session = UciEngineSession {
        description: Default::default(),
        stdin: Some(spawned.stdin),
        stdout: LineReader::new(spawned.stdout, MAX_LINE_BYTES, LineOverflow::Refuse),
        control: spawned.control,
        output,
        log,
        stderr_task: Some(stderr_task),
        timeouts,
    };
    if let Err(error) = session.start(&cancel).await {
        session.terminate().await;
        return Err(error);
    }
    Ok(Box::new(session))
}
