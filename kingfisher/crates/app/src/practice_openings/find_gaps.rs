//! Finds opponent replies that the repertoire does not answer.

use std::collections::BTreeSet;

use shakmaty::san::San;
use shakmaty::Position;

use super::port::MovePopularity;
use super::read_repertoire::{Edge, PositionKey, Repertoire};

/// One opponent reply for which the repertoire has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverageGap {
    /// SAN moves from a repertoire root to the gap position.
    pub line: Vec<String>,
    /// SAN of the unanswered opponent reply.
    pub opponent_move: String,
    /// Position after the opponent reply.
    pub position: PositionKey,
    /// Games in which the reply was played, when popularity is available.
    pub games: Option<u64>,
}

/// All opponent replies without an answer in the repertoire.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoverageReport {
    /// Gaps in deterministic traversal order.
    pub gaps: Vec<CoverageGap>,
}

impl Repertoire {
    /// Reports opponent replies without a repertoire answer.
    ///
    /// Without `popularity` only gaps visible in the tree are reported. With
    /// it, replies played in games that are absent from the repertoire are
    /// reported too, carrying their game counts.
    pub fn coverage(&self, popularity: Option<&dyn MovePopularity>) -> CoverageReport {
        let mut report = CoverageReport::default();
        let mut visited: BTreeSet<PositionKey> = BTreeSet::new();
        let mut stack: Vec<(PositionKey, Vec<String>)> = self
            .roots()
            .iter()
            .rev()
            .map(|key| (key.clone(), Vec::new()))
            .collect();
        while let Some((key, path)) = stack.pop() {
            if !visited.insert(key.clone()) {
                continue;
            }
            let Some(position) = self.position(&key) else {
                continue;
            };
            let edges = self.edges_at(&key);
            if position.turn() != self.color() {
                self.collect_opponent_gaps(
                    position,
                    edges,
                    &path,
                    popularity,
                    &mut report,
                );
            }
            for edge in edges.iter().rev() {
                let mut child_path = path.clone();
                child_path.push(edge.san.clone());
                stack.push((edge.child.clone(), child_path));
            }
        }
        report
    }

    fn collect_opponent_gaps(
        &self,
        position: &shakmaty::Chess,
        edges: &[Edge],
        path: &[String],
        popularity: Option<&dyn MovePopularity>,
        report: &mut CoverageReport,
    ) {
        let played = popularity.map_or_else(Vec::new, |port| port.replies(position));
        for edge in edges {
            let child_has_answer = self
                .position(&edge.child)
                .is_some_and(|child| child.turn() == self.color())
                && !self.edges_at(&edge.child).is_empty();
            if child_has_answer {
                continue;
            }
            let games = played
                .iter()
                .find(|played| played.san == edge.san)
                .map(|played| played.games);
            report.gaps.push(CoverageGap {
                line: extend_line(path, &edge.san),
                opponent_move: edge.san.clone(),
                position: edge.child.clone(),
                games,
            });
        }
        if popularity.is_some() {
            for played in played {
                let known = edges.iter().any(|edge| edge.san == played.san);
                if known {
                    continue;
                }
                let Some(gap) =
                    missing_move_gap(position, &played.san, &played.games, path)
                else {
                    continue;
                };
                report.gaps.push(gap);
            }
        }
    }
}

fn extend_line(path: &[String], san: &str) -> Vec<String> {
    let mut line = path.to_vec();
    line.push(san.to_owned());
    line
}

fn missing_move_gap(
    position: &shakmaty::Chess,
    san_text: &str,
    games: &u64,
    path: &[String],
) -> Option<CoverageGap> {
    let san: San = san_text.parse().ok()?;
    let chess_move = san.to_move(position).ok()?;
    let after = position.clone().play(chess_move).ok()?;
    Some(CoverageGap {
        line: extend_line(path, san_text),
        opponent_move: san_text.to_owned(),
        position: PositionKey::of(&after),
        games: Some(*games),
    })
}
