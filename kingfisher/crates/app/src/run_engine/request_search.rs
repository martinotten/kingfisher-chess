//! Search requests, search lines and search results.

use std::fmt;
use std::num::NonZeroU16;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Move};

/// A positive number of principal variations requested from an engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MultiPv(NonZeroU16);

impl MultiPv {
    /// Creates a line count; zero is not a valid line count.
    pub fn new(lines: u16) -> Option<Self> {
        NonZeroU16::new(lines).map(Self)
    }

    /// Returns the number of lines as a plain integer.
    pub fn get(self) -> u16 {
        self.0.get()
    }
}

impl Default for MultiPv {
    fn default() -> Self {
        Self(NonZeroU16::MIN)
    }
}

impl fmt::Display for MultiPv {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Time left on each clock for a timed search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Clock {
    /// Time left for White.
    pub white: Duration,
    /// Time left for Black.
    pub black: Duration,
    /// Increment added to White's clock per move.
    pub white_increment: Duration,
    /// Increment added to Black's clock per move.
    pub black_increment: Duration,
    /// Moves until the next time control, when the engine knows it.
    pub moves_to_go: Option<u32>,
}

/// How long or how deeply an engine should search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SearchLimit {
    /// Search until the caller sends stop.
    Infinite,
    /// Stop after this many plies.
    Depth(u32),
    /// Stop after visiting this many nodes.
    Nodes(u64),
    /// Stop after this much thinking time.
    MoveTime(Duration),
    /// Search within the clocks of a game.
    Clock(Clock),
}

/// A request to search a position reached by playing moves from a start position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRequest {
    /// The start position, including its castling mode.
    pub position: Chess,
    /// Legal moves played from the start position, including Chess960 castling.
    pub moves: Vec<Move>,
    /// The number of principal variations to ask for.
    pub multipv: MultiPv,
    /// The search limit.
    pub limit: SearchLimit,
}

/// An engine evaluation from White's point of view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Score {
    /// A score in centipawns from White's point of view.
    Centipawns(i32),
    /// A forced mate in this many moves from White's point of view; negative means White is mated.
    Mate(i32),
}

/// Whether a score is exact or only a bound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScoreBound {
    /// The score is exact within the search.
    #[default]
    Exact,
    /// The real score is at least this value.
    Lower,
    /// The real score is at most this value.
    Upper,
}

/// An engine's win, draw and loss expectation in permille.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wdl {
    /// White's side to move win chance in permille.
    pub win: u16,
    /// Draw chance in permille.
    pub draw: u16,
    /// Loss chance in permille.
    pub loss: u16,
}

/// One principal variation reported by the engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchLine {
    /// The MultiPV rank, counting from one.
    pub multipv: MultiPv,
    /// The search depth in plies.
    pub depth: u32,
    /// The selective depth reached.
    pub seldepth: u32,
    /// The number of nodes visited.
    pub nodes: u64,
    /// The number of nodes per second.
    pub nps: u64,
    /// The hash table usage in permille.
    pub hashfull: u32,
    /// The number of tablebase hits.
    pub tbhits: u64,
    /// The thinking time the engine reported.
    pub time: Duration,
    /// The evaluation from White's point of view.
    pub score: Score,
    /// Whether the evaluation is a bound.
    pub bound: ScoreBound,
    /// The win/draw/loss expectation when the engine reported one.
    pub wdl: Option<Wdl>,
    /// The legal part of the principal variation.
    pub pv: Vec<Move>,
}

/// The result of one search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchEnd {
    /// The best move, or none when the side to move has no reply.
    pub best_move: Option<Move>,
    /// The expected reply to the best move, when the engine gave one.
    pub ponder: Option<Move>,
}
