//! Requests, limits, options and remembered settings of a game review.

use std::time::Duration;

use kingfisher_domain::edit_tree::Revision;
use kingfisher_domain::game_tree::GameTree;
use serde::{Deserialize, Serialize};

use crate::run_engine::{EngineBinary, OptionValue, SearchLimit};

/// How long or how deeply the engine searches each reviewed position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ReviewLimit {
    /// Search for this many milliseconds per position.
    Time {
        /// Thinking time in milliseconds; must be positive.
        millis: u64,
    },
    /// Search to this many plies per position.
    Depth {
        /// Maximum depth in plies; must be positive.
        plies: u32,
    },
    /// Search this many nodes per position.
    Nodes {
        /// Node budget; must be positive.
        nodes: u64,
    },
}

impl Default for ReviewLimit {
    fn default() -> Self {
        Self::Time { millis: 500 }
    }
}

impl ReviewLimit {
    /// Whether the limit is usable for an engine search.
    pub fn is_valid(self) -> bool {
        match self {
            Self::Time { millis } => millis > 0,
            Self::Depth { plies } => plies > 0,
            Self::Nodes { nodes } => nodes > 0,
        }
    }

    /// Converts a valid limit into an engine search limit.
    pub fn to_search_limit(self) -> Option<SearchLimit> {
        if !self.is_valid() {
            return None;
        }
        Some(match self {
            Self::Time { millis } => SearchLimit::MoveTime(Duration::from_millis(millis)),
            Self::Depth { plies } => SearchLimit::Depth(plies),
            Self::Nodes { nodes } => SearchLimit::Nodes(nodes),
        })
    }
}

/// Stable identifier of an installed engine chosen for reviews.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EngineId(String);

impl EngineId {
    /// Creates an engine identifier from its stable text.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The identifier text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The engine binary and options used for a review request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewEngine {
    /// Executable started for the review.
    pub binary: EngineBinary,
    /// Options sent before the first search.
    pub options: Vec<OptionValue>,
}

impl ReviewEngine {
    /// Whether the binary path and option names and values are usable.
    pub fn is_valid(&self) -> bool {
        !self.binary.path.as_os_str().is_empty()
            && self
                .binary
                .arguments
                .iter()
                .all(|argument| !argument.contains(['\n', '\r']))
            && self.options.iter().all(option_is_valid)
    }
}

pub(super) fn option_is_valid(option: &OptionValue) -> bool {
    let name_ok = !option.name().trim().is_empty() && !option.name().contains(['\n', '\r']);
    if !name_ok {
        return false;
    }
    match option {
        OptionValue::Check { .. } | OptionValue::Spin { .. } | OptionValue::Button { .. } => true,
        OptionValue::Combo { value, .. } | OptionValue::String { value, .. } => {
            !value.contains(['\n', '\r'])
        }
    }
}

/// What the report writes back into the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewOptions {
    /// Mark only mistakes and blunders; other quality marks are left alone.
    pub only_mark_mistakes: bool,
    /// Add the engine's best line as a variation after a bad move.
    pub add_better_variation: bool,
    /// Store the engine evaluation in the move's comment.
    pub add_evaluations: bool,
    /// Replace earlier quality marks and evaluations instead of keeping them.
    pub overwrite_earlier_marks: bool,
    /// Compare the game with the opening book and mark where it left it.
    pub compare_with_book: bool,
}

impl Default for ReviewOptions {
    fn default() -> Self {
        Self {
            only_mark_mistakes: false,
            add_better_variation: true,
            add_evaluations: true,
            overwrite_earlier_marks: false,
            compare_with_book: true,
        }
    }
}

/// Everything one game review needs: a tree snapshot, the engine and options.
#[derive(Clone, Debug)]
pub struct ReviewRequest {
    /// Snapshot whose main line is reviewed.
    pub tree: GameTree,
    /// Revision the snapshot was taken at.
    pub revision: Revision,
    /// Engine used for all searches.
    pub engine: ReviewEngine,
    /// Search limit per position.
    pub limit: ReviewLimit,
    /// Report and edit options.
    pub options: ReviewOptions,
}

/// Result of loading remembered review settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewSettingsLoad {
    /// The loaded settings with invalid values replaced by defaults.
    pub settings: ReviewSettings,
    /// Settings whose stored value was replaced, each reported once.
    pub replaced: Vec<ReviewSettingName>,
}

/// All remembered review settings grouped for convenience.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReviewSettings {
    /// Chosen installed engine, resolved to a binary by the caller.
    pub engine: Option<EngineId>,
    /// Search limit per position.
    pub limit: ReviewLimit,
    /// Report and edit options.
    pub options: ReviewOptions,
}

impl ReviewSettings {
    /// Builds a request from stored settings, a game snapshot and the chosen engine.
    pub fn request(
        &self,
        tree: GameTree,
        revision: Revision,
        engine: ReviewEngine,
    ) -> ReviewRequest {
        ReviewRequest {
            tree,
            revision,
            engine,
            limit: self.limit,
            options: self.options,
        }
    }
}

/// The name of a remembered setting whose value was replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewSettingName {
    /// The chosen installed engine identifier.
    Engine,
    /// The per-position search limit.
    Limit,
    /// The only-mark-mistakes option.
    OnlyMarkMistakes,
    /// The add-better-variation option.
    AddBetterVariation,
    /// The add-evaluations option.
    AddEvaluations,
    /// The overwrite-earlier-marks option.
    OverwriteEarlierMarks,
    /// The compare-with-book option.
    CompareWithBook,
}
