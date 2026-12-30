//! The engine port: launch, options, search, stop.

mod describe_engine;
mod error;
mod port;
mod record_engine_log;
mod request_search;
#[cfg(test)]
mod tests;

pub use describe_engine::{EngineBinary, EngineDescription, EngineOption, OptionValue};
pub use error::{EngineError, OptionRejection};
pub use port::{EngineLauncher, EngineSession, LineSink};
pub use record_engine_log::{EngineLog, EngineLogDirection, EngineLogEntry};
pub use request_search::{
    Clock, MultiPv, Score, ScoreBound, SearchEnd, SearchLimit, SearchLine, SearchRequest, Wdl,
};
