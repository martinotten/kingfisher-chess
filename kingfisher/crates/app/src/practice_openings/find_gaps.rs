//! Finds opponent replies that the repertoire does not answer.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::convert::Infallible;

use shakmaty::{Chess, Move, Position};

use super::read_repertoire::{Edge, PositionKey, Repertoire};

/// A reply is worth preparing when it is played in one of this many games.
const COMMON_SHARE: u64 = 20;

/// Fewer games than this say nothing about a reply.
const COMMON_GAMES: u64 = 3;

/// A move played in games, with how often it was played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayedMove {
    /// The move.
    pub chess_move: Move,
    /// SAN of the move.
    pub san: String,
    /// Number of games in which it was played.
    pub games: u64,
}

/// One opponent reply for which the repertoire has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverageGap {
    /// SAN moves from a repertoire root to the gap position.
    pub line: Vec<String>,
    /// SAN of the unanswered opponent reply.
    pub opponent_move: String,
    /// Where to add moves: after the reply, or before it when the repertoire
    /// does not know the reply.
    pub position: PositionKey,
    /// Games in which the reply was played, when they were counted.
    pub games: Option<u64>,
}

/// All opponent replies without an answer in the repertoire.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoverageReport {
    /// Gaps by how often they were met, then in the order of the repertoire.
    pub gaps: Vec<CoverageGap>,
}

impl Repertoire {
    /// Reports the opponent replies in the repertoire that it does not answer.
    pub fn coverage(&self) -> CoverageReport {
        match self.coverage_in_games(|_| Ok::<_, Infallible>(Vec::new())) {
            Ok(report) => report,
        }
    }

    /// Also reports common replies that the repertoire does not know.
    ///
    /// `replies` delivers what was played from a position with the opponent to move.
    ///
    /// # Errors
    ///
    /// Returns the first error of `replies`.
    pub fn coverage_in_games<E>(
        &self,
        mut replies: impl FnMut(&Chess) -> Result<Vec<PlayedMove>, E>,
    ) -> Result<CoverageReport, E> {
        let mut gaps = Vec::new();
        let mut visited: BTreeSet<PositionKey> = BTreeSet::new();
        let mut stack: Vec<(PositionKey, Vec<String>)> = self
            .roots()
            .iter()
            .rev()
            .map(|key| (key.clone(), Vec::new()))
            .collect();
        while let Some((key, path)) = stack.pop() {
            let Some(position) = self.position(&key).filter(|_| visited.insert(key.clone())) else {
                continue;
            };
            let edges = self.edges_at(&key);
            if position.turn() != self.color() {
                let played = replies(position)?;
                let unanswered = edges.iter().filter(|edge| !self.answers(edge));
                gaps.extend(unanswered.map(|edge| known_gap(&path, edge, &played)));
                gaps.extend(unknown_gaps(&path, &key, edges, &played));
            }
            for edge in edges.iter().rev() {
                stack.push((edge.child.clone(), extend_line(&path, &edge.san)));
            }
        }
        gaps.sort_by_key(|gap| Reverse(gap.games));
        Ok(CoverageReport { gaps })
    }

    fn answers(&self, reply: &Edge) -> bool {
        !self.edges_at(&reply.child).is_empty()
    }
}

/// A reply the repertoire contains without an answer.
fn known_gap(path: &[String], reply: &Edge, played: &[PlayedMove]) -> CoverageGap {
    CoverageGap {
        line: extend_line(path, &reply.san),
        opponent_move: reply.san.clone(),
        position: reply.child.clone(),
        games: played
            .iter()
            .find(|played| played.chess_move == reply.chess_move)
            .map(|played| played.games),
    }
}

/// Common replies the repertoire does not contain.
fn unknown_gaps(
    path: &[String],
    position: &PositionKey,
    known: &[Edge],
    played: &[PlayedMove],
) -> impl Iterator<Item = CoverageGap> {
    let total: u64 = played.iter().map(|played| played.games).sum();
    let least = total.div_ceil(COMMON_SHARE).max(COMMON_GAMES);
    let common = played.iter().filter(move |played| {
        played.games >= least
            && !known
                .iter()
                .any(|edge| edge.chess_move == played.chess_move)
    });
    common.map(|played| CoverageGap {
        line: extend_line(path, &played.san),
        opponent_move: played.san.clone(),
        position: position.clone(),
        games: Some(played.games),
    })
}

fn extend_line(path: &[String], san: &str) -> Vec<String> {
    let mut line = path.to_vec();
    line.push(san.to_owned());
    line
}
