//! Descriptions of an engine binary and the options it offers.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::error::OptionRejection;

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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

    /// The value the engine uses when nothing else is configured.
    pub fn default_value(&self) -> Option<OptionValue> {
        let name = self.name().to_owned();
        match self {
            Self::Check { default, .. } => Some(OptionValue::Check {
                name,
                value: *default,
            }),
            Self::Spin { default, .. } => Some(OptionValue::Spin {
                name,
                value: *default,
            }),
            Self::Combo { default, .. } => Some(OptionValue::Combo {
                name,
                value: default.clone(),
            }),
            Self::String { default, .. } => Some(OptionValue::String {
                name,
                value: default.clone(),
            }),
            Self::Button { .. } => None,
        }
    }

    /// Checks a value against this option's kind and limits.
    ///
    /// # Errors
    ///
    /// Returns the reason an incompatible or out-of-range value was refused.
    pub fn check(&self, value: &OptionValue) -> Result<(), OptionRejection> {
        if !value.name().eq_ignore_ascii_case(self.name()) || !name_and_value_safe(value) {
            return Err(OptionRejection::InvalidText);
        }
        match (self, value) {
            (Self::Check { .. }, OptionValue::Check { .. })
            | (Self::String { .. }, OptionValue::String { .. })
            | (Self::Button { .. }, OptionValue::Button { .. }) => Ok(()),
            (Self::Spin { min, max, .. }, OptionValue::Spin { value, .. }) => {
                if value < min || value > max {
                    Err(OptionRejection::OutOfRange)
                } else {
                    Ok(())
                }
            }
            (Self::Combo { choices, .. }, OptionValue::Combo { value, .. }) => {
                if choices.iter().any(|choice| choice == value) {
                    Ok(())
                } else {
                    Err(OptionRejection::InvalidChoice)
                }
            }
            _ => Err(OptionRejection::WrongType),
        }
    }

    /// Whether `value` can be sent to an engine for this option.
    pub fn accepts(&self, value: &OptionValue) -> bool {
        self.check(value).is_ok()
    }
}

fn name_and_value_safe(value: &OptionValue) -> bool {
    let safe_name = !value.name().is_empty() && !value.name().contains(['\n', '\r']);
    let safe_value = |text: &str| !text.contains(['\n', '\r']);
    safe_name
        && match value {
            OptionValue::Check { .. } | OptionValue::Spin { .. } | OptionValue::Button { .. } => {
                true
            }
            OptionValue::Combo { value, .. } | OptionValue::String { value, .. } => {
                safe_value(value)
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
