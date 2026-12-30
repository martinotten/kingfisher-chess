//! Turns a finished game report into editable tree commands.

use std::collections::BTreeMap;

use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::game_tree::{GameTree, Glyph, NodeId, Step};
use kingfisher_domain::position_score::Score;
use kingfisher_domain::rate_moves::MoveQuality;
use kingfisher_domain::read_comment::{read, set_eval};
use shakmaty::Move as ChessMove;

use super::build_report::{MoveReport, OpeningExit};
use super::describe_review::{ReviewOptions, ReviewRequest};
use super::read_engine_lines::PositionEvaluation;
use super::read_mainline::MainlineData;

const NOVELTY_GLYPH: Glyph = Glyph(146);
const MAX_VARIATION_PLIES: usize = 10;

/// Builds the edit list for a game report snapshot.
pub(super) fn build_edits(
    request: &ReviewRequest,
    data: &MainlineData,
    analyses: &BTreeMap<usize, PositionEvaluation>,
    moves: &[MoveReport],
    opening_left: Option<OpeningExit>,
) -> Vec<Edit> {
    let mut builder = EditBuilder {
        options: request.options,
        glyphs: BTreeMap::new(),
        slots: BTreeMap::new(),
        scratch: request.tree.clone(),
        edits: Vec::new(),
    };
    builder.add_moves(request, data, analyses, moves);
    if request.options.compare_with_book
        && let Some(exit) = opening_left
    {
        builder.add_novelty(request, data, exit);
    }
    builder.edits
}

struct EditBuilder {
    options: ReviewOptions,
    glyphs: BTreeMap<NodeId, Vec<Glyph>>,
    slots: BTreeMap<NodeId, usize>,
    scratch: GameTree,
    edits: Vec<Edit>,
}

impl EditBuilder {
    fn add_moves(
        &mut self,
        request: &ReviewRequest,
        data: &MainlineData,
        analyses: &BTreeMap<usize, PositionEvaluation>,
        moves: &[MoveReport],
    ) {
        for (index, report) in moves.iter().enumerate() {
            self.add_quality(request, report);
            if self.options.add_evaluations
                && !report.is_null
                && let Some(score) = report.score_after
            {
                self.add_evaluation(request, report.node, score);
            }
            if self.options.add_better_variation
                && let Some(parent) = data.nodes.get(index)
                && let Some(line) = analyses.get(&index).and_then(PositionEvaluation::best_line)
                && self.wants_variation(report)
            {
                self.add_variation(request, *parent, line.moves.as_slice());
            }
        }
    }

    fn wants_variation(&self, report: &MoveReport) -> bool {
        if report.is_null {
            return false;
        }
        match report.quality {
            Some(MoveQuality::Mistake | MoveQuality::Blunder) => true,
            Some(MoveQuality::Dubious) if !self.options.only_mark_mistakes => true,
            _ => false,
        }
    }

    fn add_quality(&mut self, request: &ReviewRequest, report: &MoveReport) {
        if self.options.only_mark_mistakes
            && !matches!(
                report.quality,
                Some(MoveQuality::Mistake | MoveQuality::Blunder)
            )
        {
            return;
        }
        let node = report.node;
        let desired = report.quality.map(MoveQuality::glyph);
        let current = self.glyphs.entry(node).or_insert_with(|| {
            request
                .tree
                .node(node)
                .map(|item| item.glyphs().to_vec())
                .unwrap_or_default()
        });
        let has_quality = current.iter().any(|glyph| is_quality_glyph(*glyph));
        if !self.options.overwrite_earlier_marks && has_quality {
            return;
        }
        if self.options.overwrite_earlier_marks {
            let stale: Vec<Glyph> = current
                .iter()
                .copied()
                .filter(|glyph| is_quality_glyph(*glyph) && Some(*glyph) != desired)
                .collect();
            for glyph in stale {
                current.retain(|item| *item != glyph);
                self.edits.push(Edit::ToggleGlyph { node, glyph });
            }
        }
        if let Some(glyph) = desired
            && !current.contains(&glyph)
        {
            current.retain(|item| !is_quality_glyph(*item));
            current.push(glyph);
            current.sort_unstable();
            self.edits.push(Edit::ToggleGlyph { node, glyph });
        }
    }

    fn add_evaluation(&mut self, request: &ReviewRequest, node: NodeId, score: Score) {
        let Some(item) = request.tree.node(node) else {
            return;
        };
        let existing = item
            .comments()
            .iter()
            .any(|comment| read(comment).eval.is_some());
        if existing && !self.options.overwrite_earlier_marks {
            return;
        }
        let Some(text) = update_eval_comment(item.comments(), score, existing) else {
            return;
        };
        self.edits.push(Edit::SetComment { node, text });
    }

    fn add_novelty(&mut self, request: &ReviewRequest, data: &MainlineData, exit: OpeningExit) {
        let Some(node) = data.nodes.get(exit.ply + 1).copied() else {
            return;
        };
        let glyphs = self.glyphs.entry(node).or_insert_with(|| {
            request
                .tree
                .node(node)
                .map(|item| item.glyphs().to_vec())
                .unwrap_or_default()
        });
        if glyphs.contains(&NOVELTY_GLYPH) {
            return;
        }
        glyphs.push(NOVELTY_GLYPH);
        glyphs.sort_unstable();
        self.edits.push(Edit::ToggleGlyph {
            node,
            glyph: NOVELTY_GLYPH,
        });
    }

    fn add_variation(&mut self, request: &ReviewRequest, parent: NodeId, moves: &[ChessMove]) {
        let Some(branch) = build_branch(&mut self.scratch, parent, moves) else {
            return;
        };
        let slot = self
            .slots
            .entry(parent)
            .or_insert_with(|| request.tree.children(parent).map_or(0, <[NodeId]>::len));
        let attach_slot = *slot;
        *slot += 1;
        self.edits.push(Edit::Attach {
            parent,
            slot: attach_slot,
            branch,
        });
    }
}

fn is_quality_glyph(glyph: Glyph) -> bool {
    MoveQuality::from_glyph(glyph).is_some()
}

fn update_eval_comment(comments: &[String], score: Score, existing: bool) -> Option<String> {
    let mut updated = comments.to_vec();
    if existing {
        for comment in &mut updated {
            if read(comment).eval.is_some() {
                *comment = set_eval(comment, Some(score));
            }
        }
    } else {
        let token = set_eval("", Some(score));
        match updated.first_mut() {
            Some(first) if !first.is_empty() => *first = format!("{token} {first}"),
            Some(first) => *first = token,
            None => updated.push(token),
        }
    }
    let text = updated
        .into_iter()
        .filter(|comment| !comment.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!text.is_empty()).then_some(text)
}

fn build_branch(
    scratch: &mut GameTree,
    parent: NodeId,
    moves: &[ChessMove],
) -> Option<kingfisher_domain::game_tree::RemovedBranch> {
    let mut current = parent;
    let mut first = None;
    for mv in moves.iter().take(MAX_VARIATION_PLIES) {
        let step = Step::Move(*mv);
        if has_child(scratch, current, step) {
            break;
        }
        let Ok(child) = scratch.add_step(current, step) else {
            break;
        };
        first.get_or_insert(child);
        current = child;
    }
    let first = first?;
    scratch.remove(first).ok()
}

fn has_child(tree: &GameTree, node: NodeId, step: Step) -> bool {
    tree.children(node).is_some_and(|children| {
        children.iter().any(|child| {
            tree.node(*child)
                .and_then(|item| item.step())
                .is_some_and(|existing| existing == step)
        })
    })
}
