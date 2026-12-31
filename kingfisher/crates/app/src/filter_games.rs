//! The typed game filter and board condition shared by database searches.

mod apply_folding;
mod describe_condition;
mod describe_filter;
mod error;
mod filter_text;
mod judge_condition;

#[cfg(test)]
mod tests;

pub use apply_folding::SPECIAL_REPLACEMENTS;
pub use describe_condition::{
    BoardCondition, BoardRule, CapturedPiece, Material, MaterialDifference, PieceCounts,
    PieceOnSquare, PiecePattern, PiecesCondition, PlayedMove, Step, StepRelation,
};
pub use describe_filter::{
    GameFilter, PartialDate, PlayerColour, PlayerFilter, RatingRange, validate_filter,
};
pub use error::FilterError;
pub use filter_text::{
    FoldMode, LATIN_ACCENTED, LATIN_PLAIN, fold_mode_for_text, normalize_search_text, search_terms,
};
pub use judge_condition::{ConditionMatcher, validate_condition};
