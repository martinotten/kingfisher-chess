//! Descriptions of an engine binary and the options it offers.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// How to start an engine binary.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EngineBinary {
    /// The path of the executable.
    pub path: PathBuf,
    /// Arguments passed before the engine starts.
    pub arguments: Vec<String>,
}

impl EngineBinary {
    /// Creates a binary description without arguments.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            arguments: Vec::new(),
        }
    }

    /// The working directory: the folder that contains the binary.
    pub fn working_dir(&self) -> Option<&Path> {
        self.path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
    }
}

/// Everything an engine says about itself during the UCI handshake.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EngineDescription {
    /// The engine name from `id name`.
    pub name: String,
    /// The engine author from `id author`.
    pub author: String,
    /// The options the engine offers, in the order it reported them.
    pub options: Vec<EngineOption>,
}

/// One option a UCI engine offers, with its default and limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineOption {
    /// A boolean option.
    Check {
        /// The option name.
        name: String,
        /// The value used when the caller sets nothing.
        default: bool,
    },
    /// A bounded integer option.
    Spin {
        /// The option name.
        name: String,
        /// The value used when the caller sets nothing.
        default: i64,
        /// The smallest accepted value.
        min: i64,
        /// The largest accepted value.
        max: i64,
    },
    /// A choice between named values.
    Combo {
        /// The option name.
        name: String,
        /// The value used when the caller sets nothing.
        default: String,
        /// The allowed values.
        choices: Vec<String>,
    },
    /// A button that triggers an action on the engine.
    Button {
        /// The option name.
        name: String,
    },
    /// A free text option.
    String {
        /// The option name.
        name: String,
        /// The value used when the caller sets nothing.
        default: String,
    },
}

impl EngineOption {
    /// The name the engine gave this option.
    pub fn name(&self) -> &str {
        match self {
            Self::Check { name, .. }
            | Self::Spin { name, .. }
            | Self::Combo { name, .. }
            | Self::Button { name }
            | Self::String { name, .. } => name,
        }
    }
}

/// A typed option value the caller wants to send to the engine.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OptionValue {
    /// A boolean option value.
    Check {
        /// The option name.
        name: String,
        /// The requested value.
        value: bool,
    },
    /// A bounded integer option value.
    Spin {
        /// The option name.
        name: String,
        /// The requested value.
        value: i64,
    },
    /// A choice option value.
    Combo {
        /// The option name.
        name: String,
        /// The requested value.
        value: String,
    },
    /// A free text option value.
    String {
        /// The option name.
        name: String,
        /// The requested value.
        value: String,
    },
    /// A button press.
    Button {
        /// The option name.
        name: String,
    },
}

impl OptionValue {
    /// The name of the option being set.
    pub fn name(&self) -> &str {
        match self {
            Self::Check { name, .. }
            | Self::Spin { name, .. }
            | Self::Combo { name, .. }
            | Self::String { name, .. }
            | Self::Button { name } => name,
        }
    }
}
