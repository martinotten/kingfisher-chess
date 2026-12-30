//! Commands embedded in PGN comments and the readable comment text.
//!
//! A comment consists of readable text and commands such as `[%eval 0.35]`,
//! `[%clk 0:01:00]`, `[%emt ...]`, `[%csl ...]` and `[%cal ...]`. Unknown
//! commands are kept in order so a round trip through [`read`] and [`write`]
//! does not lose them.

use std::time::Duration;

use shakmaty::Square;

use crate::position_score::Score;

mod edit_comment;
mod format_shapes;
mod read_parts;
mod write_parts;

pub use edit_comment::{set_clock, set_elapsed_move_time, set_eval, set_shapes};
pub use format_shapes::{Shape, ShapeBrush, extract_markups, replace_shapes};
pub use read_parts::read;
pub use write_parts::write;

/// The readable part of a comment with all command markup removed.
pub fn comment_text(comment: &str) -> String {
    read(comment).text
}

/// One highlighted square from a `[%csl ...]` command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Circle {
    /// Highlight colour.
    pub brush: ShapeBrush,
    /// Highlighted square.
    pub square: Square,
}

/// One arrow from a `[%cal ...]` command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrow {
    /// Arrow colour.
    pub brush: ShapeBrush,
    /// Tail square.
    pub from: Square,
    /// Head square.
    pub to: Square,
}

/// A command whose name or value is not understood.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownCommand {
    /// Command name without `[%` and its value.
    pub name: String,
    /// Value after the name, trimmed.
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Eval,
    Clock,
    Elapsed,
    Circles,
    Arrows,
    Unknown(usize),
}

/// Parsed commands and readable text of one PGN comment.
#[derive(Clone, Debug)]
pub struct CommentParts {
    /// Readable text with all command markup removed.
    pub text: String,
    /// Evaluation command.
    pub eval: Option<Score>,
    /// Clock command.
    pub clock: Option<Duration>,
    /// Elapsed move time command.
    pub elapsed_move_time: Option<Duration>,
    /// Highlighted squares.
    pub circles: Vec<Circle>,
    /// Arrows.
    pub arrows: Vec<Arrow>,
    /// Commands that could not be parsed.
    pub unknown: Vec<UnknownCommand>,
    pub(super) layout: Vec<Slot>,
}

impl CommentParts {
    /// Creates empty comment parts with the given readable text.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            eval: None,
            clock: None,
            elapsed_move_time: None,
            circles: Vec::new(),
            arrows: Vec::new(),
            unknown: Vec::new(),
            layout: Vec::new(),
        }
    }
}

impl Default for CommentParts {
    fn default() -> Self {
        Self::new("")
    }
}

impl PartialEq for CommentParts {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
            && self.eval == other.eval
            && self.clock == other.clock
            && self.elapsed_move_time == other.elapsed_move_time
            && self.circles == other.circles
            && self.arrows == other.arrows
            && self.unknown == other.unknown
    }
}
