//! The engine port: launch, options, search, stop.

mod describe_engine;
mod error;
mod identify_engine;
mod port;
mod record_engine_log;
mod request_search;
#[cfg(test)]
mod tests;

pub use describe_engine::{EngineBinary, EngineDescription, EngineOption, OptionValue};
pub use error::{EngineError, OptionRejection};
pub use identify_engine::EngineId;
pub use port::{EngineLauncher, EngineSession, LineSink};
pub use record_engine_log::{EngineLog, EngineLogDirection, EngineLogEntry};
pub use request_search::{
    BestMove, Clock, MultiPv, ScoreBound, SearchEnd, SearchLimit, SearchLine, SearchRequest,
};
