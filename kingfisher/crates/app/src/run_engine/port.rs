//! The traits that the engine adapter implements.

use std::fmt;

use futures_util::future::BoxFuture;

use super::describe_engine::{EngineBinary, EngineDescription, OptionValue};
use super::error::EngineError;
use super::record_engine_log::EngineLog;
use super::request_search::{SearchEnd, SearchLine, SearchRequest};
use crate::run_jobs::Cancel;

/// A callback that receives the newest search lines.
pub struct LineSink(Box<dyn FnMut(SearchLine) + Send>);

impl LineSink {
    /// Wraps a callback into a line sink.
    pub fn new<F>(callback: F) -> Self
    where
        F: FnMut(SearchLine) + Send + 'static,
    {
        Self(Box::new(callback))
    }

    /// Delivers one line to the callback.
    pub fn call(&mut self, line: SearchLine) {
        (self.0)(line);
    }
}

impl fmt::Debug for LineSink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LineSink")
    }
}

/// Starts engine sessions.
pub trait EngineLauncher: Send + Sync {
    /// Launches an engine and completes its UCI handshake.
    fn launch(
        &self,
        engine: EngineBinary,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>>;
}

/// One live conversation with a chess engine.
pub trait EngineSession: Send {
    /// The description the engine gave during the handshake.
    fn description(&self) -> &EngineDescription;

    /// Validates and sends option values, then waits until the engine applied them.
    fn configure<'a>(
        &'a mut self,
        options: &'a [OptionValue],
    ) -> BoxFuture<'a, Result<(), EngineError>>;

    /// Searches a position, delivering lines to the sink until bestmove arrives.
    fn search<'a>(
        &'a mut self,
        request: SearchRequest,
        cancel: Cancel,
        on_line: LineSink,
    ) -> BoxFuture<'a, Result<SearchEnd, EngineError>>;

    /// Returns a clonable handle to this session's bounded log.
    fn log(&self) -> EngineLog;

    /// Stops the engine and closes the session.
    fn close(self: Box<Self>) -> BoxFuture<'static, ()>;
}
