//! Finds opponent replies that the repertoire does not answer.

use std::collections::BTreeSet;

use shakmaty::Position;
use shakmaty::san::San;

use super::port::{MovePopularity, PlayedMove};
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
                let played = popularity.map_or_else(Vec::new, |port| port.replies(position));
                let mut sink = GapSink {
                    repertoire: self,
                    position,
                    edges,
                    path: &path,
                    played,
                    include_missing: popularity.is_some(),
                    report: &mut report,
                };
                sink.collect();
            }
            for edge in edges.iter().rev() {
                let mut child_path = path.clone();
                child_path.push(edge.san.clone());
                stack.push((edge.child.clone(), child_path));
            }
        }
        report
    }
}

struct GapSink<'a> {
    repertoire: &'a Repertoire,
    position: &'a shakmaty::Chess,
    edges: &'a [Edge],
    path: &'a [String],
    played: Vec<PlayedMove>,
    include_missing: bool,
    report: &'a mut CoverageReport,
}

impl GapSink<'_> {
    fn collect(&mut self) {
        for edge in self.edges {
            if let Some(gap) = self.tree_gap(edge) {
                self.report.gaps.push(gap);
            }
        }
        if !self.include_missing {
            return;
        }
        for played in &self.played {
            if !self.edges.iter().any(|edge| edge.san == played.san)
                && let Some(gap) = self.missing_gap(played)
            {
                self.report.gaps.push(gap);
            }
        }
    }

    fn tree_gap(&self, edge: &Edge) -> Option<CoverageGap> {
        let has_answer = self
            .repertoire
            .position(&edge.child)
            .is_some_and(|child| child.turn() == self.repertoire.color())
            && !self.repertoire.edges_at(&edge.child).is_empty();
        if has_answer {
            return None;
        }
        let games = self
            .played
            .iter()
            .find(|played| played.san == edge.san)
            .map(|played| played.games);
        Some(CoverageGap {
            line: extend_line(self.path, &edge.san),
            opponent_move: edge.san.clone(),
            position: edge.child.clone(),
            games,
        })
    }

    fn missing_gap(&self, played: &PlayedMove) -> Option<CoverageGap> {
        let san: San = played.san.parse().ok()?;
        let chess_move = san.to_move(self.position).ok()?;
        let after = self.position.clone().play(chess_move).ok()?;
        Some(CoverageGap {
            line: extend_line(self.path, &played.san),
            opponent_move: played.san.clone(),
            position: PositionKey::of(&after),
            games: Some(played.games),
        })
    }
}

fn extend_line(path: &[String], san: &str) -> Vec<String> {
    let mut line = path.to_vec();
    line.push(san.to_owned());
    line
}
