//! Plain values describing the engines and the visible analysis of a tab.

use std::fmt;
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shakmaty::Chess;

use crate::run_engine::{
    EngineBinary, EngineError, MultiPv, OptionValue, SearchLimit, SearchLine, SearchRequest,
};

/// Stable identifier of an engine inside one tab's analysis.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EngineId(String);

impl EngineId {
    /// Creates an engine identifier from text.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Borrows the identifier as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EngineId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// How an engine process is started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineProgram {
    /// Path of the engine executable.
    pub path: PathBuf,
    /// Arguments passed to the engine process.
    pub arguments: Vec<String>,
}

impl EngineProgram {
    /// Creates a program description without arguments.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            arguments: Vec::new(),
        }
    }

    pub(super) fn binary(&self) -> EngineBinary {
        EngineBinary {
            path: self.path.clone(),
            arguments: self.arguments.clone(),
        }
    }
}

/// A positive number of principal variations requested per search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LineCount(NonZeroU16);

impl LineCount {
    /// Creates a line count; zero is not a valid line count.
    pub fn new(lines: u16) -> Option<Self> {
        NonZeroU16::new(lines).map(Self)
    }

    /// Returns the number of lines.
    pub fn get(self) -> u16 {
        self.0.get()
    }

    pub(super) fn multipv(self) -> MultiPv {
        MultiPv::new(self.get()).unwrap_or_default()
    }
}

impl Default for LineCount {
    fn default() -> Self {
        Self(NonZeroU16::MIN)
    }
}

/// How long or how deeply an engine searches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AnalysisLimit {
    /// Search until the position changes or the engine is stopped.
    #[default]
    Infinite,
    /// Stop after this many plies.
    Depth(u32),
    /// Stop after this much thinking time.
    Time(Duration),
    /// Stop after visiting this many nodes.
    Nodes(u64),
}

impl AnalysisLimit {
    fn search_limit(self) -> SearchLimit {
        match self {
            Self::Infinite => SearchLimit::Infinite,
            Self::Depth(depth) => SearchLimit::Depth(depth),
            Self::Time(time) => SearchLimit::MoveTime(time),
            Self::Nodes(nodes) => SearchLimit::Nodes(nodes),
        }
    }
}

/// A typed value of one engine option.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SettingValue {
    /// A boolean option.
    Check(bool),
    /// A bounded integer option.
    Spin(i64),
    /// One of the engine's named choices.
    Combo(String),
    /// Free text.
    Text(String),
}

/// One option sent to an engine before it searches.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OptionSetting {
    /// The option name the engine advertises.
    pub name: String,
    /// The requested value.
    pub value: SettingValue,
}

impl OptionSetting {
    /// Creates an option setting.
    pub fn new(name: impl Into<String>, value: SettingValue) -> Self {
        Self {
            name: name.into(),
            value,
        }
    }

    fn option_value(&self) -> OptionValue {
        let name = self.name.clone();
        match &self.value {
            SettingValue::Check(value) => OptionValue::Check {
                name,
                value: *value,
            },
            SettingValue::Spin(value) => OptionValue::Spin {
                name,
                value: *value,
            },
            SettingValue::Combo(value) => OptionValue::Combo {
                name,
                value: value.clone(),
            },
            SettingValue::Text(value) => OptionValue::String {
                name,
                value: value.clone(),
            },
        }
    }
}

/// The lines, limit and options one engine uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SearchSettings {
    /// Number of principal variations to request.
    pub lines: LineCount,
    /// Search limit.
    pub limit: AnalysisLimit,
    /// Engine options applied before searching.
    pub options: Vec<OptionSetting>,
}

impl SearchSettings {
    pub(super) fn option_values(&self) -> Vec<OptionValue> {
        self.options
            .iter()
            .map(OptionSetting::option_value)
            .collect()
    }

    pub(super) fn search_request(&self, position: &Chess) -> SearchRequest {
        SearchRequest {
            position: position.clone(),
            moves: Vec::new(),
            multipv: self.lines.multipv(),
            limit: self.limit.search_limit(),
        }
    }
}

/// One engine chosen for a tab together with its program and settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineConfig {
    /// Identifier of the engine in this tab.
    pub id: EngineId,
    /// Program started for this engine.
    pub program: EngineProgram,
    /// Settings used for this engine.
    pub settings: SearchSettings,
}

impl EngineConfig {
    /// Creates an engine configuration.
    pub fn new(id: EngineId, program: EngineProgram, settings: SearchSettings) -> Self {
        Self {
            id,
            program,
            settings,
        }
    }
}

/// Lifecycle of one engine in the analysis state.
#[derive(Debug, PartialEq, Eq)]
pub enum EngineStatus {
    /// The engine is turned off.
    Off,
    /// The engine is enabled and preparing or waiting for a search.
    Starting,
    /// A search is running.
    Running,
    /// The current search ended on its own.
    Finished,
    /// The engine failed and does not restart until it is turned on again.
    Failed(EngineError),
}

/// The lines shown for one engine, tied to the position they belong to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShownLines {
    /// The position has no legal moves, so there is nothing to analyse.
    NoLegalMoves {
        /// The shown position.
        position: Chess,
    },
    /// The engine is enabled and has no lines for the shown position yet.
    Waiting {
        /// The shown position.
        position: Chess,
    },
    /// Lines that were computed for exactly this position.
    Ready {
        /// The position the lines belong to.
        position: Chess,
        /// Lines ordered by their MultiPV rank.
        lines: Vec<SearchLine>,
    },
    /// The engine is off or failed and has no lines for this position.
    Empty {
        /// The shown position.
        position: Chess,
    },
}

impl ShownLines {
    /// The position these lines or state belong to.
    pub fn position(&self) -> &Chess {
        match self {
            Self::NoLegalMoves { position }
            | Self::Waiting { position }
            | Self::Ready { position, .. }
            | Self::Empty { position } => position,
        }
    }

    /// The shown lines, empty when there are none.
    pub fn lines(&self) -> &[SearchLine] {
        match self {
            Self::Ready { lines, .. } => lines,
            Self::NoLegalMoves { .. } | Self::Waiting { .. } | Self::Empty { .. } => &[],
        }
    }
}

/// The visible state of one engine for the shown position.
#[derive(Debug, PartialEq, Eq)]
pub struct EngineAnalysis {
    /// Identifier of the engine.
    pub id: EngineId,
    /// Current settings of the engine.
    pub settings: SearchSettings,
    /// Whether the user turned the engine on.
    pub enabled: bool,
    /// Lifecycle state of the engine.
    pub status: EngineStatus,
    /// Lines for the shown position and the explicit empty states.
    pub lines: ShownLines,
}

/// A consistent view of one tab's analysis.
#[derive(Debug, PartialEq, Eq)]
pub struct AnalysisSnapshot {
    /// The position the analysis is shown for.
    pub position: Chess,
    /// Whether running engines is currently permitted.
    pub allowed: bool,
    /// One entry per engine, in the order the engines were chosen.
    pub engines: Vec<EngineAnalysis>,
}

impl AnalysisSnapshot {
    /// Finds one engine's visible state by identifier.
    pub fn engine(&self, id: &EngineId) -> Option<&EngineAnalysis> {
        self.engines.iter().find(|engine| &engine.id == id)
    }
}

pub(super) fn repeat_engine_error(error: &EngineError) -> EngineError {
    match error {
        EngineError::NotFound(path) => EngineError::NotFound(path.clone()),
        EngineError::NotExecutable(path) => EngineError::NotExecutable(path.clone()),
        EngineError::NotAnEngine => EngineError::NotAnEngine,
        EngineError::Cancelled => EngineError::Cancelled,
        EngineError::Silent => EngineError::Silent,
        EngineError::Crashed { stderr, stdout } => EngineError::Crashed {
            stderr: stderr.clone(),
            stdout: stdout.clone(),
        },
        EngineError::RejectedOption { name, reason } => EngineError::RejectedOption {
            name: name.clone(),
            reason: *reason,
        },
        EngineError::InvalidRequest => EngineError::InvalidRequest,
    }
}

pub(super) fn repeat_status(status: &EngineStatus) -> EngineStatus {
    match status {
        EngineStatus::Off => EngineStatus::Off,
        EngineStatus::Starting => EngineStatus::Starting,
        EngineStatus::Running => EngineStatus::Running,
        EngineStatus::Finished => EngineStatus::Finished,
        EngineStatus::Failed(error) => EngineStatus::Failed(repeat_engine_error(error)),
    }
}
