//! Plain values describing the engines and the visible analysis of a tab.

use std::fmt;

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Move, Position};

use crate::run_engine::{
    EngineBinary, EngineError, MultiPv, OptionValue, SearchLimit, SearchLine, SearchRequest,
};

use super::error::AnalyseError;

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

/// The game path leading to the shown position.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PositionPath {
    start: Chess,
    moves: Vec<Move>,
    shown: Chess,
    history: Vec<Move>,
}

impl PositionPath {
    /// Validates all moves from `start` and builds the path to the shown node.
    pub fn new(start: Chess, moves: Vec<Move>) -> Result<Self, AnalyseError> {
        let mut current = start.clone();
        let mut last_irreversible = 0;
        for (index, mv) in moves.iter().enumerate() {
            let irreversible = current.is_irreversible(*mv);
            current = current.play(*mv).map_err(|_| AnalyseError::IllegalMove)?;
            if irreversible {
                last_irreversible = index + 1;
            }
        }
        let history = moves.iter().skip(last_irreversible).copied().collect();
        Ok(Self {
            start,
            moves,
            shown: current,
            history,
        })
    }

    /// The position the moves start from.
    pub fn start(&self) -> &Chess {
        &self.start
    }

    /// The legal moves from the start position to the shown position.
    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    /// The shown position after playing all moves.
    pub fn position(&self) -> &Chess {
        &self.shown
    }

    pub(super) fn history(&self) -> &[Move] {
        &self.history
    }

    pub(super) fn search_request(&self, settings: &SearchSettings) -> SearchRequest {
        SearchRequest {
            position: self.start.clone(),
            moves: self.moves.clone(),
            searchmoves: Vec::new(),
            multipv: settings.lines,
            limit: settings.limit,
        }
    }
}

/// The lines, limit and options one engine uses.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SearchSettings {
    /// Number of principal variations to request.
    pub lines: MultiPv,
    /// Search limit.
    pub limit: SearchLimit,
    /// Engine options applied before searching.
    pub options: Vec<OptionValue>,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            lines: MultiPv::default(),
            limit: SearchLimit::Infinite,
            options: Vec::new(),
        }
    }
}

/// One engine chosen for a tab together with its binary and settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineConfig {
    /// Identifier of the engine in this tab.
    pub id: EngineId,
    /// Name the engine reported in its UCI handshake.
    pub name: String,
    /// Binary started for this engine.
    pub binary: EngineBinary,
    /// Settings used for this engine.
    pub settings: SearchSettings,
}

impl EngineConfig {
    /// Creates an engine configuration whose display name is its id.
    pub fn new(id: EngineId, binary: EngineBinary, settings: SearchSettings) -> Self {
        let name = id.as_str().to_owned();
        Self {
            id,
            name,
            binary,
            settings,
        }
    }

    /// Creates an engine configuration with its reported UCI name.
    pub fn named(
        id: EngineId,
        name: impl Into<String>,
        binary: EngineBinary,
        settings: SearchSettings,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            binary,
            settings,
        }
    }
}

/// Lifecycle of one engine in the analysis state.
#[derive(Clone, Debug, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineAnalysis {
    /// Identifier of the engine.
    pub id: EngineId,
    /// Display name the engine reported in its UCI handshake.
    pub name: String,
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
