//! Commands embedded in PGN comments.
//!
//! A comment consists of readable text and commands such as `[%eval 0.35]`,
//! `[%clk 0:01:00]`, `[%emt ...]`, `[%csl ...]` and `[%cal ...]`. Commands that
//! are not understood are kept verbatim as structured unknown commands so a
//! round trip through [`read`] and [`write`] does not lose them.

use std::time::Duration;

use shakmaty::Square;

mod edit_comment;
mod read_parts;
mod write_parts;

pub use edit_comment::{set_clock, set_elapsed_move_time, set_eval, set_shapes};
pub use read_parts::read;
pub use write_parts::write;

/// A score in hundredths of a pawn.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Centipawns(pub f64);

/// An engine evaluation in a PGN comment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Eval {
    /// Centipawn score from White's point of view.
    Centipawns(Centipawns),
    /// Mate in this many moves; negative when White is mated.
    Mate(i32),
}

/// Colour code of a PGN square or arrow command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ShapeColor {
    /// Green.
    Green,
    /// Red.
    Red,
    /// Yellow.
    Yellow,
    /// Blue.
    Blue,
}

impl ShapeColor {
    /// PGN code letter of this colour.
    pub fn code(self) -> char {
        match self {
            Self::Green => 'G',
            Self::Red => 'R',
            Self::Yellow => 'Y',
            Self::Blue => 'B',
        }
    }

    /// Parses a PGN colour code letter.
    pub fn parse(code: char) -> Option<Self> {
        match code {
            'G' => Some(Self::Green),
            'R' => Some(Self::Red),
            'Y' => Some(Self::Yellow),
            'B' => Some(Self::Blue),
            _ => None,
        }
    }
}

/// One highlighted square from a `[%csl ...]` command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Circle {
    /// Highlight colour.
    pub color: ShapeColor,
    /// Highlighted square.
    pub square: Square,
}

/// One arrow from a `[%cal ...]` command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrow {
    /// Arrow colour.
    pub color: ShapeColor,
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
    pub eval: Option<Eval>,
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
