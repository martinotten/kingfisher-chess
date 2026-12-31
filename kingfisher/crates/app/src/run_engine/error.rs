//! Failures of the engine port.

use std::path::PathBuf;

use thiserror::Error;

/// Why an option value was not sent to the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum OptionRejection {
    /// The value kind does not match the option kind the engine offers.
    #[error("the option has a different kind")]
    WrongType,
    /// A spin value is outside the engine's limits.
    #[error("the value is outside the option limits")]
    OutOfRange,
    /// A combo value is not one of the engine's choices.
    #[error("the value is not one of the choices")]
    InvalidChoice,
    /// A name or value contains characters that could inject commands.
    #[error("the name or value contains a line break")]
    InvalidText,
}

/// A failure while launching, configuring, searching on or closing an engine.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum EngineError {
    /// The engine binary does not exist.
    #[error("engine binary not found: {}", .0.display())]
    NotFound(PathBuf),
    /// The engine binary cannot be executed.
    #[error("engine binary is not executable: {}", .0.display())]
    NotExecutable(PathBuf),
    /// The program ran but did not speak the UCI handshake.
    #[error("the program is not a UCI engine")]
    NotAnEngine,
    /// The operation was cancelled.
    #[error("the engine operation was cancelled")]
    Cancelled,
    /// The engine did not answer in time and was killed.
    #[error("the engine did not answer in time")]
    Silent,
    /// The engine exited or broke its output during a search.
    #[error("the engine crashed")]
    Crashed {
        /// The last lines the engine wrote to stderr.
        stderr: Vec<String>,
        /// The last lines the engine wrote to stdout.
        stdout: Vec<String>,
    },
    /// An option was not sent because its name or value was invalid or out of limits.
    #[error("engine option {name} was rejected: {reason}")]
    RejectedOption {
        /// The option name that was rejected.
        name: String,
        /// The reason the option was rejected.
        reason: OptionRejection,
    },
    /// The search request names an illegal move.
    #[error("the search request is not a legal position")]
    InvalidRequest,
}
